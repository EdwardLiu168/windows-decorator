//! 系统层（第 9/17/18/29/32/33/34/35/55 条）：托盘、全局热键、音量/亮度真实控制、
//! 进程排行、全屏/最大化检测、全局光标、单实例、开机自启。
use std::sync::mpsc::Sender;

#[derive(Clone, Debug)]
pub struct ProcRow {
    pub name: String,
    pub cpu: f32,      // %
    pub mem_mb: f32,
    pub own: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum DisplayMode { Normal, Maximized, Fullscreen }

// ---------- 非 Windows 桩（本地 cargo check 用，实机走 windows 分支） ----------
#[cfg(not(windows))]
pub mod imp {
    use super::*;
    pub fn cursor_pos() -> Option<(f32, f32)> { None }
    pub fn left_down() -> bool { false }
    pub fn display_mode() -> DisplayMode { DisplayMode::Normal }
    pub fn cursor_monitor() -> Option<(f32, f32, f32, f32)> { None }
    pub fn volume_get() -> Option<f32> { None }
    pub fn volume_set(_v: f32) {}
    pub fn brightness_get() -> Option<f32> { None }
    pub fn brightness_set(_v: f32) {}
    pub fn processes(_prev: &mut std::collections::HashMap<String, (u64, std::time::Instant)>) -> Vec<ProcRow> { Vec::new() }
    pub fn storage() -> Option<(f32, String)> { None }
    pub fn gpu_percent() -> Option<f32> { None }
    pub fn single_instance() -> bool { true }
    pub fn autostart_get() -> bool { false }
    pub fn autostart_set(_on: bool) {}
    pub fn hotkey_start(_mods: u32, _vk: u32, _tx: Sender<()>) -> Result<u32, String> { Err("非 Windows".into()) }
    pub fn volume_watch_start(_tx: Sender<f32>) {}
    pub fn tray_start(_tx: Sender<&'static str>) {}
    pub fn hotkey_stop(_tid: u32) {}
    pub fn ime_native() -> Option<bool> { None }
}

#[cfg(windows)]
pub mod imp {
    use super::*;
    use std::collections::HashMap;
    use std::time::Instant;
    use windows::core::{Interface, PCWSTR, PWSTR};
    use windows::Win32::Foundation::*;
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::Media::Audio::*;
    use windows::Win32::Media::Audio::Endpoints::*;
    use windows::Win32::System::Com::*;
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    use windows::Win32::System::ProcessStatus::*;
    use windows::Win32::System::Registry::*;
    use windows::Win32::System::Threading::*;
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    use windows::Win32::UI::WindowsAndMessaging::*;

    fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }

    pub fn cursor_pos() -> Option<(f32, f32)> {
        unsafe {
            let mut pt = POINT::default();
            GetCursorPos(&mut pt).ok()?;
            Some((pt.x as f32, pt.y as f32))
        }
    }
    pub fn left_down() -> bool {
        unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 }
    }

    /// 前台窗口模式（第 29 条）：盖满显示器=真全屏隐藏；盖满工作区=最大化紧凑胶囊。
    /// 按前台窗口所在显示器判断（第 32 条多屏），排除自己进程。
    pub fn display_mode() -> DisplayMode {
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.0.is_null() { return DisplayMode::Normal; }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == GetCurrentProcessId() { return DisplayMode::Normal; }
            // 桌面/任务栏是 shell 窗口且盖满屏幕：不排除会被判真全屏，岛突然消失
            // （C# CheckDisplayMode 同样排除 Progman/WorkerW/Shell_TrayWnd）
            let mut cls = [0u16; 256];
            let n = GetClassNameW(hwnd, &mut cls);
            if n > 0 {
                let name = String::from_utf16_lossy(&cls[..n as usize]);
                if matches!(name.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd"
                            | "Shell_SecondaryTrayWnd" | "Windows.UI.Core.CoreWindow") {
                    return DisplayMode::Normal;
                }
            }
            let mut rect = RECT::default();
            if GetWindowRect(hwnd, &mut rect).is_err() { return DisplayMode::Normal; }
            let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            if !GetMonitorInfoW(mon, &mut mi).as_bool() { return DisplayMode::Normal; }
            let covers = |r: RECT| rect.left <= r.left + 2 && rect.top <= r.top + 2
                && rect.right >= r.right - 2 && rect.bottom >= r.bottom - 2;
            if covers(mi.rcMonitor) { DisplayMode::Fullscreen }
            else if covers(mi.rcWork) { DisplayMode::Maximized }
            else { DisplayMode::Normal }
        }
    }

    /// 光标所在显示器矩形（物理像素），启动时把岛放到这块屏（第 32 条）
    pub fn cursor_monitor() -> Option<(f32, f32, f32, f32)> {
        unsafe {
            let mut pt = POINT::default();
            GetCursorPos(&mut pt).ok()?;
            let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            if !GetMonitorInfoW(mon, &mut mi).as_bool() { return None; }
            let r = mi.rcMonitor;
            Some((r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32))
        }
    }

    // ---------- 音量：CoreAudio 真实控制（第 5/17/18 条，轮询 150ms 近实时同步） ----------
    fn endpoint_volume() -> Option<IAudioEndpointVolume> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let device = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?;
            device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()
        }
    }
    pub fn volume_get() -> Option<f32> {
        unsafe { endpoint_volume()?.GetMasterVolumeLevelScalar().ok() }
    }
    pub fn volume_set(v: f32) {
        unsafe {
            if let Some(ev) = endpoint_volume() {
                let _ = ev.SetMasterVolumeLevelScalar(v.clamp(0.0, 1.0), std::ptr::null());
            }
        }
    }


    // ---------- 音量事件驱动实时同步（第 18 条，对照 C# RegisterControlChangeNotify） ----------
    #[windows::core::implement(IAudioEndpointVolumeCallback)]
    struct VolumeCallback {
        tx: std::sync::Mutex<Sender<f32>>,
    }
    impl IAudioEndpointVolumeCallback_Impl for VolumeCallback_Impl {
        fn OnNotify(&self, pnotify: *mut AUDIO_VOLUME_NOTIFICATION_DATA)
            -> windows::core::Result<()>
        {
            if !pnotify.is_null() {
                let v = unsafe { (*pnotify).fMasterVolume };
                if let Ok(tx) = self.tx.lock() { let _ = tx.send(v.clamp(0.0, 1.0)); }
            }
            Ok(())
        }
    }
    /// 注册音量变化回调，键盘/系统改音量立刻推送（旧版 200ms 轮询+重建枚举器有延迟）。
    /// 回调对象与 endpoint 泄漏保活（进程生命周期，与 C# 持有 callback 同理）。
    pub fn volume_watch_start(tx: Sender<f32>) {
        std::thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let Some(ev) = endpoint_volume() else {
                eprintln!("[volume] endpoint unavailable, event watch off");
                return;
            };
            let cb: IAudioEndpointVolumeCallback =
                VolumeCallback { tx: std::sync::Mutex::new(tx) }.into();
            if let Err(e) = ev.RegisterControlChangeNotify(&cb) {
                eprintln!("[volume] RegisterControlChangeNotify failed: {e:?}");
                return;
            }
            std::mem::forget(cb);
            std::mem::forget(ev);
            loop { std::thread::sleep(std::time::Duration::from_secs(3600)); }
        });
    }


    // ---------- 托盘（第 33 条）：自写 Win32 Shell_NotifyIcon + 独立消息线程 ----------
    // tray-icon crate 在 eframe/winit 下菜单事件收不到（关闭/隐藏/设置全不能用），
    // 改原生实现：左键展开/收起、双击显示/隐藏、右键菜单逐项发动作到 UI 线程。
    pub fn tray_start(tx: Sender<&'static str>) {
        std::thread::spawn(move || unsafe {
            use windows::Win32::UI::Shell::*;
            const WM_TRAY: u32 = WM_APP + 1;
            // 静态保存 sender 给窗口过程用
            static TX: std::sync::OnceLock<std::sync::Mutex<Sender<&'static str>>> =
                std::sync::OnceLock::new();
            let _ = TX.set(std::sync::Mutex::new(tx));
            unsafe extern "system" fn wnd_proc(
                hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM,
            ) -> LRESULT {
                const WM_TRAY_CB: u32 = WM_APP + 1;
                let send = |a: &'static str| {
                    if let Some(tx) = TX.get() {
                        if let Ok(tx) = tx.lock() { let _ = tx.send(a); }
                    }
                };
                if msg == WM_TRAY_CB {
                    match (lparam.0 as u32) & 0xFFFF { // VERSION_4: 低字事件、高字图标ID，整字匹配右键永远收不到
                        WM_LBUTTONUP => send("expand"),
                        WM_LBUTTONDBLCLK => send("hide"),
                        WM_RBUTTONUP | WM_CONTEXTMENU => {
                            let mut pt = POINT::default();
                            let _ = GetCursorPos(&mut pt);
                            if let Ok(menu) = CreatePopupMenu() {
                                let items: [(u32, &str); 6] = [
                                    (1, "展开/收起灵动岛"), (2, "显示/隐藏灵动岛"),
                                    (3, "天气"), (4, "资源占用"),
                                    (5, "打开设置"), (6, "退出 Windows Decorator"),
                                ];
                                for (id, label) in items {
                                    if id == 6 {
                                        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                                    }
                                    let w: Vec<u16> = label.encode_utf16().chain([0]).collect();
                                    let _ = AppendMenuW(menu, MF_STRING, id as usize,
                                                        PCWSTR(w.as_ptr()));
                                }
                                let _ = SetForegroundWindow(hwnd);
                                let cmd = TrackPopupMenu(menu,
                                    TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
                                    pt.x, pt.y, 0, hwnd, None);
                                let _ = DestroyMenu(menu);
                                let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
                                match cmd.0 {
                                    1 => send("expand"), 2 => send("hide"),
                                    3 => send("weather"), 4 => send("resource"),
                                    5 => send("settings"), 6 => send("quit"),
                                    _ => {}
                                }
                            }
                        }
                        _ => {}
                    }
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            let class_name = wide("WindowsDecoratorTrayWnd");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wnd_proc),
                lpszClassName: PCWSTR(class_name.as_ptr()),
                ..Default::default()
            };
            RegisterClassW(&wc);
            let hwnd = match CreateWindowExW(
                WINDOW_EX_STYLE(0), PCWSTR(class_name.as_ptr()), PCWSTR::null(),
                WINDOW_STYLE(0), 0, 0, 0, 0, None, None, None, None) {
                Ok(h) => h,
                Err(e) => { eprintln!("[tray] CreateWindowEx failed: {e:?}"); return; }
            };
            let icon = LoadIconW(None, IDI_APPLICATION).unwrap_or_default();
            let mut nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: 1,
                uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                uCallbackMessage: WM_TRAY,
                hIcon: icon,
                ..Default::default()
            };
            let tip: Vec<u16> = "Windows Decorator — 左键展开/收起，右键菜单"
                .encode_utf16().collect();
            nid.szTip[..tip.len().min(127)].copy_from_slice(&tip[..tip.len().min(127)]);
            if !Shell_NotifyIconW(NIM_ADD, &nid).as_bool() {
                eprintln!("[tray] Shell_NotifyIcon NIM_ADD failed");
                return;
            }
            nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            let _ = Shell_NotifyIconW(NIM_SETVERSION, &nid);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        });
    }

    // ---------- 亮度：WMI 笔记本路径（第 17 条，C# 同接口） ----------
    // root\WMI: WmiMonitorBrightness.CurrentBrightness 读；
    // WmiMonitorBrightnessMethods.WmiSetBrightness(Timeout, Brightness) 写，吸附 Level 档位。
    fn wmi_connect() -> Option<windows::Win32::System::Wmi::IWbemServices> {
        use windows::Win32::System::Wmi::*;
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let _ = CoInitializeSecurity(None, -1, None, None,
                RPC_C_AUTHN_LEVEL_DEFAULT, RPC_C_IMP_LEVEL_IMPERSONATE, None,
                EOAC_NONE, None);
            let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
            let ns = windows::core::BSTR::from("root\\WMI");
            let svc = locator.ConnectServer(&ns, None, None, None, 0, None, None).ok()?;
            // 关键：WMI 要求代理 impersonation>=IMPERSONATE，否则 ExecQuery 拒绝访问。
            // CoInitializeSecurity 进程级只能成功一次且常输给媒体/音量线程（RPC_E_TOO_LATE），
            // 必须对每个代理 CoSetProxyBlanket（C# System.Management 内部替你做了）。
            let hr = CoSetProxyBlanket(&svc, 10 /* RPC_C_AUTHN_WINNT */, 0 /* RPC_C_AUTHZ_NONE */,
                PCWSTR::null(), RPC_C_AUTHN_LEVEL_PKT_PRIVACY /* C# System.Management default; CALL silently ignored on write */, RPC_C_IMP_LEVEL_IMPERSONATE,
                None, EOAC_NONE);
            if hr.is_err() { eprintln!("[brightness] CoSetProxyBlanket failed: {hr:?}"); }
            Some(svc)
        }
    }
    fn blanket<T: windows::core::Interface>(obj: &T) {
        unsafe {
            if let Ok(unk) = obj.cast::<windows::core::IUnknown>() {
                let _ = CoSetProxyBlanket(&unk, 10, 0, PCWSTR::null(),
                    RPC_C_AUTHN_LEVEL_PKT_PRIVACY /* C# System.Management default; CALL silently ignored on write */, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE);
            }
        }
    }
    fn wmi_query_first(svc: &windows::Win32::System::Wmi::IWbemServices, wql: &str)
        -> Option<windows::Win32::System::Wmi::IWbemClassObject>
    {
        use windows::Win32::System::Wmi::*;
        unsafe {
            let lang = windows::core::BSTR::from("WQL");
            let q = windows::core::BSTR::from(wql);
            let en = svc.ExecQuery(&lang, &q,
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None)
                .map_err(|e| eprintln!("[brightness] ExecQuery failed: {e:?}")).ok()?;
            blanket(&en); // 枚举器代理也要 impersonate，只设 svc 不够（C# 内部全设）
            let mut objs = [None];
            let mut returned = 0u32;
            // WBEM_INFINITE=-1：冷启动枚举可能超 2 秒，超时别当无对象
            let hr = en.Next(-1, &mut objs, &mut returned);
            if hr.is_err() { eprintln!("[brightness] WMI Next failed: {hr:?}"); return None; }
            if returned == 0 { eprintln!("[brightness] query empty: {wql}"); return None; }
            let obj = objs[0].take()?;
            blanket(&obj);
            Some(obj)
        }
    }
    fn variant_u8(obj: &windows::Win32::System::Wmi::IWbemClassObject, name: &str) -> Option<u8> {
        unsafe {
            let mut var = windows::core::VARIANT::default();
            obj.Get(PCWSTR(wide(name).as_ptr()), 0, &mut var, None, None).ok()?;
            let n = i32::try_from(&var).ok()?;
            Some(n.clamp(0, 100) as u8)
        }
    }

    /// 99: GUI exe 的 eprintln 根本看不见，旧诊断等于没诊断。
    /// 亮度日志落 %AppData%\WindowsDecorator\brightness.log，可回读定位。
    fn blog(msg: &str) {
        eprintln!("[brightness] {msg}");
        if let Ok(appdata) = std::env::var("APPDATA") {
            let dir = std::path::Path::new(&appdata).join("WindowsDecorator");
            let _ = std::fs::create_dir_all(&dir);
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true)
                .open(dir.join("brightness.log")) {
                let _ = writeln!(f, "{msg}");
            }
        }
    }
    /// 99 新路径（不重复 WMI 旧改法）：IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS
    /// 直达显卡驱动的内屏亮度接口（\.\LCD），WMI 写后回读没变时兜底。
    fn brightness_set_ioctl(target: u8) -> bool {
        use windows::Win32::Devices::DeviceAndDriverInstallation::*;
        use windows::Win32::Storage::FileSystem::*;
        use windows::Win32::System::IO::DeviceIoControl;
        const IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS: u32 = 0x0023_049C;
        const IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS: u32 = 0x0023_0498;
        #[repr(C)]
        struct DisplayBrightness { policy: u8, ac: u8, dc: u8 }
        // 枚举真实设备接口路径（\\.\LCD 等猜测路径全 open failed）：
        // GUID_DEVINTERFACE_MONITOR + GUID_DEVINTERFACE_DISPLAY_ADAPTER
        let mut paths: Vec<Vec<u16>> = Vec::new();
        for guid in [
            windows::core::GUID::from_u128(0xe6f07b5f_ee97_4a90_b076_33f57bf4eaa7),
            windows::core::GUID::from_u128(0x5b45201d_f2f2_4f3b_85bb_30ff1f953599),
        ] {
            unsafe {
                let Ok(set) = SetupDiGetClassDevsW(Some(&guid), PCWSTR::null(), None,
                    DIGCF_PRESENT | DIGCF_DEVICEINTERFACE) else { continue };
                let mut idx = 0u32;
                loop {
                    let mut iface = SP_DEVICE_INTERFACE_DATA {
                        cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                        ..Default::default()
                    };
                    if SetupDiEnumDeviceInterfaces(set, None, &guid, idx, &mut iface).is_err() { break; }
                    idx += 1;
                    let mut need = 0u32;
                    let _ = SetupDiGetDeviceInterfaceDetailW(set, &iface, None, 0, Some(&mut need), None);
                    if need == 0 { continue; }
                    let mut buf = vec![0u8; need as usize];
                    let detail = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
                    (*detail).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
                    if SetupDiGetDeviceInterfaceDetailW(set, &iface, Some(detail), need, None, None).is_ok() {
                        let path_ptr = std::ptr::addr_of!((*detail).DevicePath) as *const u16;
                        let mut len = 0usize;
                        while *path_ptr.add(len) != 0 { len += 1; }
                        paths.push(std::slice::from_raw_parts(path_ptr, len + 1).to_vec());
                    }
                }
                let _ = SetupDiDestroyDeviceInfoList(set);
            }
        }
        blog(&format!("ioctl enumerated {} device paths", paths.len()));
        for dev in &paths {
            unsafe {
                // 设备 IOCTL 常需 0 访问权限，GENERIC_WRITE 会被拒
                let h = CreateFileW(PCWSTR(dev.as_ptr()), 0,
                    FILE_SHARE_READ | FILE_SHARE_WRITE, None,
                    OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, None)
                    .or_else(|_| CreateFileW(PCWSTR(dev.as_ptr()),
                        GENERIC_READ.0 | GENERIC_WRITE.0,
                        FILE_SHARE_READ | FILE_SHARE_WRITE, None,
                        OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, None));
                let Ok(h) = h else {
                    blog(&format!("ioctl open {} failed", String::from_utf16_lossy(dev)));
                    continue;
                };
                let mut cur = DisplayBrightness { policy: 0, ac: 0, dc: 0 };
                let mut ret = 0u32;
                let q = DeviceIoControl(h, IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS,
                    None, 0, Some(&mut cur as *mut _ as *mut _),
                    std::mem::size_of::<DisplayBrightness>() as u32,
                    Some(&mut ret), None);
                blog(&format!("ioctl {} query ok={} policy={} ac={} dc={}",
                    String::from_utf16_lossy(dev), q.is_ok(), cur.policy, cur.ac, cur.dc));
                if q.is_err() { let _ = CloseHandle(h); continue; }
                let set = DisplayBrightness { policy: 3, ac: target, dc: target };
                let r = DeviceIoControl(h, IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS,
                    Some(&set as *const _ as *const _),
                    std::mem::size_of::<DisplayBrightness>() as u32,
                    None, 0, Some(&mut ret), None);
                blog(&format!("ioctl set {target} ok={} err={:?}", r.is_ok(), r.as_ref().err()));
                let _ = CloseHandle(h);
                if r.is_ok() { return true; }
            }
        }
        false
    }
    // 亮度缓存：WMI 连接/实例路径/入参类/档位只建一次（写线程 thread_local）。
    // 旧版每次拖动都全连接+三轮枚举+250ms 睡眠+回读，延迟肉眼可见。
    struct BrightCache {
        svc: windows::Win32::System::Wmi::IWbemServices,
        exec_path: windows::core::BSTR,
        full_path: windows::core::BSTR,
        in_class: windows::Win32::System::Wmi::IWbemClassObject,
        levels: Option<Vec<u8>>,
        last_snapped: Option<i32>,
    }
    thread_local! {
        static BRIGHT_CACHE: std::cell::RefCell<Option<BrightCache>> =
            const { std::cell::RefCell::new(None) };
    }
    fn bright_cache_build() -> Option<BrightCache> {
        use windows::Win32::System::Wmi::*;
        let svc = wmi_connect()?;
        let obj = wmi_query_first(&svc, "SELECT * FROM WmiMonitorBrightnessMethods WHERE Active=TRUE")
            .or_else(|| wmi_query_first(&svc, "SELECT * FROM WmiMonitorBrightnessMethods"))?;
        unsafe {
            let mut path_var = windows::core::VARIANT::default();
            let _ = obj.Get(PCWSTR(wide("__PATH").as_ptr()), 0, &mut path_var, None, None);
            let full_path = match windows::core::BSTR::try_from(&path_var) {
                Ok(p) if !p.is_empty() => p,
                _ => {
                    let mut name_var = windows::core::VARIANT::default();
                    let _ = obj.Get(PCWSTR(wide("InstanceName").as_ptr()), 0, &mut name_var, None, None);
                    match windows::core::BSTR::try_from(&name_var) {
                        Ok(n) if !n.is_empty() => windows::core::BSTR::from(
                            format!("WmiMonitorBrightnessMethods.InstanceName=\"{}\"", n.to_string().replace('\\', "\\\\").replace('"', "\\\""))),
                        _ => return None,
                    }
                }
            };
            let mut rel_var = windows::core::VARIANT::default();
            let _ = obj.Get(PCWSTR(wide("__RELPATH").as_ptr()), 0, &mut rel_var, None, None);
            let exec_path = windows::core::BSTR::try_from(&rel_var)
                .ok().filter(|p| !p.is_empty()).unwrap_or_else(|| full_path.clone());
            let class_path = windows::core::BSTR::from("WmiMonitorBrightnessMethods");
            let mut class_obj = None;
            let class_obj = match svc.GetObject(&class_path, Default::default(), None, Some(&mut class_obj), None) {
                Ok(()) => class_obj,
                Err(_) => None,
            };
            if let Some(c) = &class_obj { blanket(c); }
            let method_src = class_obj.as_ref().unwrap_or(&obj);
            let mut in_class = None;
            method_src.GetMethod(PCWSTR(wide("WmiSetBrightness").as_ptr()), 0,
                &mut in_class, std::ptr::null_mut()).ok()?;
            let in_class = in_class?;
            blanket(&in_class);
            let levels = brightness_levels(&svc);
            blog(&format!("brightness cache built levels={levels:?}"));
            Some(BrightCache { svc, exec_path, full_path, in_class, levels, last_snapped: None })
        }
    }
    pub fn brightness_get() -> Option<f32> {
        // 复用缓存连接读，避免每次 1.5s 轮询都重连
        let svc = BRIGHT_CACHE.with(|c| {
            let mut c = c.borrow_mut();
            if c.is_none() { *c = bright_cache_build(); }
            c.as_ref().map(|b| b.svc.clone())
        });
        let svc = match svc { Some(s) => s, None => wmi_connect()? };
        let obj = wmi_query_first(&svc, "SELECT CurrentBrightness FROM WmiMonitorBrightness WHERE Active=TRUE")
            .or_else(|| wmi_query_first(&svc, "SELECT CurrentBrightness FROM WmiMonitorBrightness"))?;
        variant_u8(&obj, "CurrentBrightness").map(|v| v as f32 / 100.0)
    }

    /// 读 WmiMonitorBrightness.Level 档位数组（VT_ARRAY|VT_UI1）
    fn brightness_levels(svc: &windows::Win32::System::Wmi::IWbemServices) -> Option<Vec<u8>> {
        let obj = wmi_query_first(svc, "SELECT Level FROM WmiMonitorBrightness WHERE Active=TRUE")
            .or_else(|| wmi_query_first(svc, "SELECT Level FROM WmiMonitorBrightness"))?;
        unsafe {
            let mut var = windows::core::VARIANT::default();
            obj.Get(PCWSTR(wide("Level").as_ptr()), 0, &mut var, None, None).ok()?;
            // VARIANT(VT_ARRAY|VT_UI1) -> SAFEARRAY 手动读
            use windows::Win32::System::Ole::{SafeArrayAccessData, SafeArrayGetUBound, SafeArrayUnaccessData};
            let inner = var.as_raw().Anonymous.Anonymous;
            if inner.vt & 0x2000 == 0 { return None; } // VT_ARRAY
            let parray = inner.Anonymous.parray as *const windows::Win32::System::Com::SAFEARRAY;
            if parray.is_null() { return None; }
            let ubound = SafeArrayGetUBound(parray, 1).ok()?;
            if ubound < 0 { return None; }
            let mut data: *mut core::ffi::c_void = std::ptr::null_mut();
            SafeArrayAccessData(parray, &mut data).ok()?;
            let levels = std::slice::from_raw_parts(
                data as *const u8, (ubound + 1) as usize).to_vec();
            let _ = SafeArrayUnaccessData(parray);
            if levels.is_empty() { None } else { Some(levels) }
        }
    }
    pub fn brightness_set(v: f32) {
        // 热路径：缓存连接/实例/入参类/档位，只 SpawnInstance+Put+ExecMethod。
        // 不再睡眠回读、不再每写落日志；Exec 失败才失效缓存重建一次，再不行 IOCTL 兜底。
        let target = (v.clamp(0.0, 1.0) * 100.0).round() as i32;
        for attempt in 0..2 {
            let result = BRIGHT_CACHE.with(|c| {
                let mut c = c.borrow_mut();
                if c.is_none() { *c = bright_cache_build(); }
                let b = c.as_mut()?;
                let snapped = b.levels.as_ref()
                    .and_then(|levels| levels.iter().copied()
                        .min_by_key(|l| (*l as i32 - target).abs()))
                    .map(|l| l as i32).unwrap_or(target);
                if b.last_snapped == Some(snapped) { return Some(true); } // 同档位不重复写
                unsafe {
                    let in_inst = b.in_class.SpawnInstance(0).ok()?;
                    blanket(&in_inst);
                    let _ = in_inst.Put(PCWSTR(wide("Timeout").as_ptr()), 0,
                        &windows::core::VARIANT::from(1u32), 0);
                    let _ = in_inst.Put(PCWSTR(wide("Brightness").as_ptr()), 0,
                        &windows::core::VARIANT::from(snapped.clamp(0, 100) as u8), 0);
                    let method = windows::core::BSTR::from("WmiSetBrightness");
                    let mut out_obj = None;
                    let ok = b.svc.ExecMethod(&b.exec_path, &method, Default::default(), None,
                        &in_inst, Some(&mut out_obj), None).is_ok()
                        || b.svc.ExecMethod(&b.full_path, &method, Default::default(), None,
                            &in_inst, Some(&mut out_obj), None).is_ok();
                    if ok { b.last_snapped = Some(snapped); }
                    Some(ok)
                }
            });
            match result {
                Some(true) => return,
                _ => {
                    BRIGHT_CACHE.with(|c| *c.borrow_mut() = None);
                    if attempt == 1 {
                        blog(&format!("wmi exec failed twice target={target}, ioctl fallback"));
                        let ok = brightness_set_ioctl(target.clamp(0, 100) as u8);
                        blog(&format!("ioctl ok={ok} target={target}"));
                    }
                }
            }
        }
    }

    /// GPU 占用（对照 C# GetGpuPercent）：PDH GPU Engine engtype_3D 实例求和。
    /// 查询句柄进程级缓存，首次 collect 只建基线返回 0。
    pub fn gpu_percent() -> Option<f32> {
        use std::sync::Mutex;
        use windows::Win32::System::Performance::*;
        static QUERY: Mutex<Option<(isize, isize)>> = Mutex::new(None);
        unsafe {
            let mut guard = QUERY.lock().ok()?;
            if guard.is_none() {
                let mut query: isize = 0;
                if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 { return None; }
                let mut counter: isize = 0;
                let path = wide(r"\GPU Engine(*)\Utilization Percentage");
                if PdhAddEnglishCounterW(query, PCWSTR(path.as_ptr()), 0, &mut counter) != 0 {
                    return None;
                }
                *guard = Some((query, counter));
                let _ = PdhCollectQueryData(query);
                return Some(0.0);
            }
            let (query, counter) = guard.unwrap();
            if PdhCollectQueryData(query) != 0 { return None; }
            let mut buf_size = 0u32;
            let mut count = 0u32;
            let _ = PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE,
                &mut buf_size, &mut count, None);
            if buf_size == 0 || count == 0 { return Some(0.0); }
            let mut buf = vec![0u8; buf_size as usize];
            let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE,
                &mut buf_size, &mut count, Some(items)) != 0 { return None; }
            let mut sum = 0.0f64;
            for i in 0..count as usize {
                let item = &*items.add(i);
                if item.FmtValue.CStatus != 0 { continue; }
                let name = item.szName.to_string().unwrap_or_default();
                if name.contains("engtype_3D") {
                    sum += item.FmtValue.Anonymous.doubleValue;
                }
            }
            Some(sum.clamp(0.0, 100.0) as f32)
        }
    }

    // ---------- 进程排行（第 35/47/63/74 条）：Toolhelp 枚举 + 内存 + CPU 差分，按应用聚合 ----------
    pub fn processes(prev: &mut HashMap<String, (u64, Instant)>) -> Vec<ProcRow> {
        unsafe {
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return Vec::new() };
            let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut agg: HashMap<String, (u64, f32, bool)> = HashMap::new(); // name -> (cpu_time_100ns, mem_mb, own)
            let own_pid = GetCurrentProcessId();
            if Process32FirstW(snap, &mut entry).is_ok() {
                loop {
                    let name = String::from_utf16_lossy(&entry.szExeFile)
                        .trim_end_matches('\0').to_string();
                    let pid = entry.th32ProcessID;
                    if pid > 4 && !name.is_empty() {
                        if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                            let mut mem_mb = 0.0f32;
                            let mut pmc = PROCESS_MEMORY_COUNTERS::default();
                            pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
                            if GetProcessMemoryInfo(h, &mut pmc, pmc.cb).is_ok() {
                                mem_mb = pmc.WorkingSetSize as f32 / 1_048_576.0;
                            }
                            let (mut c, mut e, mut k, mut u) =
                                (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
                            let mut cpu_time = 0u64;
                            if GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u).is_ok() {
                                let v = |t: FILETIME| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64;
                                cpu_time = v(k) + v(u);
                            }
                            let slot = agg.entry(name).or_insert((0, 0.0, false));
                            slot.0 += cpu_time;
                            slot.1 += mem_mb;
                            if pid == own_pid { slot.2 = true; }
                            let _ = CloseHandle(h);
                        }
                    }
                    if Process32NextW(snap, &mut entry).is_err() { break; }
                }
            }
            let _ = CloseHandle(snap);
            let now = Instant::now();
            let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64;
            let mut rows: Vec<ProcRow> = agg.into_iter().map(|(name, (cpu_time, mem_mb, own))| {
                let cpu = match prev.get(&name) {
                    Some((pt, at)) => {
                        let dt = now.duration_since(*at).as_secs_f64();
                        if dt > 0.1 {
                            ((cpu_time.saturating_sub(*pt)) as f64 / 10_000_000.0 / dt / cores * 100.0) as f32
                        } else { 0.0 }
                    }
                    None => 0.0,
                };
                prev.insert(name.clone(), (cpu_time, now));
                ProcRow { name: name.trim_end_matches(".exe").to_string(), cpu, mem_mb, own }
            }).collect();
            rows.retain(|r| r.mem_mb > 1.0 || r.cpu > 0.1);
            rows
        }
    }

    pub fn storage() -> Option<(f32, String)> {
        unsafe {
            let root = wide("C:\\");
            let (mut free, mut total, mut total_free) = (0u64, 0u64, 0u64);
            windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
                PCWSTR(root.as_ptr()), Some(&mut free), Some(&mut total), Some(&mut total_free)).ok()?;
            if total == 0 { return None; }
            let used = total - free;
            Some((used as f32 / total as f32 * 100.0,
                  format!("{:.0} / {:.0} GB", used as f64 / 1e9, total as f64 / 1e9)))
        }
    }

    // ---------- 单实例（第 9 条）/ 开机自启 ----------
    pub fn single_instance() -> bool {
        unsafe {
            let name = wide("WindowsDecoratorRustSingleInstance");
            match CreateMutexW(None, false, PCWSTR(name.as_ptr())) {
                Ok(_h) => GetLastError() != ERROR_ALREADY_EXISTS,
                Err(_) => true,
            }
        }
    }
    const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    pub fn autostart_get() -> bool {
        unsafe {
            let mut key = HKEY::default();
            if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(wide(RUN_KEY).as_ptr()), 0,
                             KEY_READ, &mut key).is_err() { return false; }
            let mut ty = REG_VALUE_TYPE::default();
            let ok = RegQueryValueExW(key, PCWSTR(wide("WindowsDecorator").as_ptr()),
                None, Some(&mut ty), None, None).is_ok();
            let _ = RegCloseKey(key);
            ok
        }
    }
    pub fn autostart_set(on: bool) {
        unsafe {
            let mut key = HKEY::default();
            if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(wide(RUN_KEY).as_ptr()), 0,
                             KEY_SET_VALUE, &mut key).is_err() { return; }
            if on {
                if let Ok(exe) = std::env::current_exe() {
                    let val = wide(&format!("\"{}\"", exe.display()));
                    let bytes = std::slice::from_raw_parts(
                        val.as_ptr() as *const u8, val.len() * 2);
                    let _ = RegSetValueExW(key, PCWSTR(wide("WindowsDecorator").as_ptr()),
                        0, REG_SZ, Some(bytes));
                }
            } else {
                let _ = RegDeleteValueW(key, PCWSTR(wide("WindowsDecorator").as_ptr()));
            }
            let _ = RegCloseKey(key);
        }
    }

    // ---------- 全局热键（第 34/55 条）：RegisterHotKey 真注册，冲突返回 Err 明确提示 ----------
    pub fn hotkey_start(mods: u32, vk: u32, tx: Sender<()>) -> Result<u32, String> {
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<u32, String>>();
        std::thread::spawn(move || unsafe {
            let tid = GetCurrentThreadId();
            let m = HOT_KEY_MODIFIERS(mods) | MOD_NOREPEAT;
            match RegisterHotKey(None, 1, m, vk) {
                Ok(()) => { let _ = ready_tx.send(Ok(tid)); }
                Err(e) => { let _ = ready_tx.send(Err(format!("{e}"))); return; }
            }
            let mut msg = MSG::default();
            loop {
                let r = GetMessageW(&mut msg, None, 0, 0);
                if r.0 <= 0 { break; }
                if msg.message == WM_HOTKEY {
                    if tx.send(()).is_err() { break; }
                } else if msg.message == WM_QUIT {
                    break;
                }
            }
            let _ = UnregisterHotKey(None, 1);
        });
        ready_rx.recv().unwrap_or_else(|_| Err("热键线程启动失败".into()))
    }
    pub fn ime_native() -> Option<bool> {
        // 输入法中英：前台窗默认 IME 窗 WM_IME_CONTROL 查转换模式，
        // IME_CMODE_NATIVE=中文。只判状态不读输入内容。
        #[link(name="imm32")]
        extern "system" { fn ImmGetDefaultIMEWnd(h: HWND) -> HWND; }
        unsafe {
            let fg = GetForegroundWindow();
            if fg.0.is_null() { return None; }
            let tid = GetWindowThreadProcessId(fg, None);
            let hkl = GetKeyboardLayout(tid).0 as usize;
            let lang = (hkl & 0xFFFF) as u16;
            if lang != 0x0804 && lang != 0x0404 && lang != 0x0C04 { return None; }
            let ime = ImmGetDefaultIMEWnd(fg);
            if ime.0.is_null() { return None; }
            // WM_IME_CONTROL=0x0283, IMC_GETCONVERSIONMODE=0x0001
            let mode = SendMessageW(ime, 0x0283, WPARAM(0x0001), LPARAM(0)).0;
            Some(mode & 0x0001 != 0)
        }
    }
    pub fn hotkey_stop(tid: u32) {
        unsafe { let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0)); }
    }
}

pub use imp::*;

/// 内存占用日志（工作集/私有），写 %AppData%\WindowsDecorator\memory.log
/// 工作集修剪：空闲折叠时把冷页还给系统（任务管理器数字真实下降，
/// 再展开时按需调回，冷页多为字体/图标缓存，调回代价小）
pub fn trim_working_set() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Memory::{GetProcessHeap, HeapCompact, HEAP_FLAGS};
        use windows::Win32::System::ProcessStatus::EmptyWorkingSet;
        use windows::Win32::System::Threading::GetCurrentProcess;
        // 先压缩堆归还空闲页，再修剪工作集（往 18MB 压，21.2→）
        let _ = HeapCompact(GetProcessHeap().unwrap_or_default(), HEAP_FLAGS(0));
        let _ = EmptyWorkingSet(GetCurrentProcess());
    }
}
pub fn log_memory(textures: usize) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::ProcessStatus::*;
        use windows::Win32::System::Threading::GetCurrentProcess;
        let mut pmc = PROCESS_MEMORY_COUNTERS_EX::default();
        pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        if GetProcessMemoryInfo(GetCurrentProcess(),
            &mut pmc as *mut _ as *mut PROCESS_MEMORY_COUNTERS, pmc.cb).is_ok() {
            if let Ok(d) = std::env::var("APPDATA") {
                let dir = format!("{d}\\WindowsDecorator");
                let _ = std::fs::create_dir_all(&dir);
                use std::io::Write;
                if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true)
                    .open(format!("{dir}\\memory.log")) {
                    let _ = writeln!(f, "working_set={:.1}MB private={:.1}MB textures={}",
                        pmc.WorkingSetSize as f64/1048576.0,
                        pmc.PrivateUsage as f64/1048576.0, textures);
                }
            }
        }
    }
    #[cfg(not(windows))]
    let _ = textures;
}
