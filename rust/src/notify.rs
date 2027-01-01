//! 消息通知：合规任务栏闪烁检测（Shell Hook HSHELL_FLASH），
//! 不读消息内容、不注入、不 Hook 对方进程。点图标只切窗口。
use std::sync::mpsc::Sender;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Qq, Wechat, WxWork, Dingtalk, Outlook }
impl Kind {
    pub fn key(self) -> &'static str {
        match self { Kind::Qq=>"qq", Kind::Wechat=>"wechat", Kind::WxWork=>"wxwork",
                     Kind::Dingtalk=>"dingtalk", Kind::Outlook=>"outlook" }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Notice { pub kind: Kind, pub hwnd: isize }

#[cfg(not(windows))]
pub fn start(_tx: Sender<Vec<Notice>>) {}
#[cfg(not(windows))]
pub fn activate(_hwnd: isize) {}
#[cfg(not(windows))]
pub fn activate_kind(_kind: Kind, _hwnd: isize) {}

#[cfg(windows)]
pub fn activate(hwnd: isize) {
    use windows::Win32::Foundation::*;
    use windows::Win32::System::Threading::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        let mut h = HWND(hwnd as *mut _);
        if !IsWindow(h).as_bool() { return; }
        // QQ 闪烁窗常是隐藏主窗/托盘窗，直接 SetForeground 无效：
        // 目标不可见时找同进程可见主窗（面积最大者）来跳
        if !IsWindowVisible(h).as_bool() {
            let mut pid=0u32; GetWindowThreadProcessId(h,Some(&mut pid));
            unsafe extern "system" fn cb(w:HWND,l:LPARAM)->BOOL{
                let st=&mut *(l.0 as *mut (u32,isize,i64));
                let mut wp=0u32; GetWindowThreadProcessId(w,Some(&mut wp));
                if wp==st.0 && IsWindowVisible(w).as_bool() {
                    let mut r=RECT::default();
                    if GetWindowRect(w,&mut r).is_ok() {
                        let area=((r.right-r.left) as i64)*((r.bottom-r.top) as i64);
                        if area>st.2 { st.1=w.0 as isize; st.2=area; }
                    }
                }
                BOOL(1)
            }
            let mut st=(pid,0isize,0i64);
            let _=EnumWindows(Some(cb),LPARAM(&mut st as *mut _ as isize));
            if st.1!=0 { h=HWND(st.1 as *mut _); }
        }
        if IsIconic(h).as_bool() { let _ = ShowWindow(h, SW_RESTORE); }
        else if !IsWindowVisible(h).as_bool() { let _ = ShowWindow(h, SW_SHOW); }
        // AttachThreadInput 绕过前台锁，保证点图标真能跳过去
        let fg = GetForegroundWindow();
        let cur = GetCurrentThreadId();
        let fg_tid = GetWindowThreadProcessId(fg, None);
        let tgt_tid = GetWindowThreadProcessId(h, None);
        let _ = AttachThreadInput(cur, fg_tid, true);
        let _ = AttachThreadInput(cur, tgt_tid, true);
        let _ = BringWindowToTop(h);
        let ok = SetForegroundWindow(h).as_bool();
        if !ok { // 前台锁兜底：短暂置顶再取消 + SwitchToThisWindow
            let _ = SetWindowPos(h, HWND_TOPMOST, 0,0,0,0,
                SWP_NOMOVE|SWP_NOSIZE|SWP_SHOWWINDOW);
            let _ = SetWindowPos(h, HWND_NOTOPMOST, 0,0,0,0,
                SWP_NOMOVE|SWP_NOSIZE|SWP_SHOWWINDOW);
            SwitchToThisWindow(h, true);
        }
        let _ = AttachThreadInput(cur, tgt_tid, false);
        let _ = AttachThreadInput(cur, fg_tid, false);
    }
}

#[cfg(windows)]
pub fn activate_kind(kind: Kind, hwnd: isize) {
    use windows::Win32::Foundation::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        let h=HWND(hwnd as *mut _);
        if IsWindow(h).as_bool() && IsWindowVisible(h).as_bool() { activate(hwnd); return; }
        // QQ 闪烁窗是临时窗常已销毁/隐藏：按进程名找该应用最大可见主窗跳转
        unsafe extern "system" fn cb(w:HWND,l:LPARAM)->BOOL{
            let st=&mut *(l.0 as *mut (Kind,isize,i64));
            if IsWindowVisible(w).as_bool() && imp::kind_of_pub(w)==Some(st.0) {
                let mut r=RECT::default();
                if GetWindowRect(w,&mut r).is_ok() {
                    let area=((r.right-r.left) as i64)*((r.bottom-r.top) as i64);
                    if area>st.2 { st.1=w.0 as isize; st.2=area; }
                }
            }
            BOOL(1)
        }
        let mut st=(kind,0isize,0i64);
        let _=EnumWindows(Some(cb),LPARAM(&mut st as *mut _ as isize));
        if st.1!=0 { activate(st.1); } else if IsWindow(h).as_bool() { activate(hwnd); }
    }
}

#[cfg(windows)]
pub fn start(tx: Sender<Vec<Notice>>) {
    std::thread::spawn(move || imp::run(tx));
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::collections::HashMap;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::*;
        use windows::Win32::System::Threading::*;
    #[link(name="user32")]
    extern "system" { fn RegisterShellHookWindow(hwnd: HWND) -> BOOL; }
    use windows::Win32::UI::WindowsAndMessaging::*;

    fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain([0]).collect()}

    pub fn log(m:&str){
        if let Ok(d)=std::env::var("APPDATA"){
            let dir=format!("{d}\\WindowsDecorator");let _=std::fs::create_dir_all(&dir);
            use std::io::Write;
            if let Ok(mut f)=std::fs::OpenOptions::new().create(true).append(true)
                .open(format!("{dir}\\notify.log")){let _=writeln!(f,"{m}");}
        }
    }
    // 根因修复：GetModuleBaseNameW 需要 PROCESS_VM_READ，LIMITED 权限恒失败→proc=None。
    // 改 QueryFullProcessImageNameW（LIMITED 即可），再兜底 Toolhelp 快照按 pid 查名（免句柄权限）。
    fn proc_name(hwnd: HWND) -> Option<String> {
        unsafe { let mut pid=0u32; GetWindowThreadProcessId(hwnd,Some(&mut pid));
            if pid==0||pid==GetCurrentProcessId(){return None;}
            if let Ok(h)=OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,false,pid){
                let mut buf=[0u16;1024]; let mut size=buf.len() as u32;
                let ok=QueryFullProcessImageNameW(h,PROCESS_NAME_FORMAT(0),
                    windows::core::PWSTR(buf.as_mut_ptr()),&mut size).is_ok();
                let _=CloseHandle(h);
                if ok&&size>0{
                    let full=String::from_utf16_lossy(&buf[..size as usize]);
                    return Some(full.rsplit('\\').next().unwrap_or(&full).to_lowercase());
                }
            }
            snapshot_name(pid) }
    }
    fn snapshot_name(pid:u32)->Option<String>{
        use windows::Win32::System::Diagnostics::ToolHelp::*;
        unsafe{ let snap=CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS,0).ok()?;
            let mut e=PROCESSENTRY32W{dwSize:std::mem::size_of::<PROCESSENTRY32W>() as u32,..Default::default()};
            let mut out=None;
            if Process32FirstW(snap,&mut e).is_ok(){ loop{
                if e.th32ProcessID==pid{
                    let end=e.szExeFile.iter().position(|&c|c==0).unwrap_or(e.szExeFile.len());
                    out=Some(String::from_utf16_lossy(&e.szExeFile[..end]).to_lowercase()); break; }
                if Process32NextW(snap,&mut e).is_err(){break;} } }
            let _=CloseHandle(snap); out }
    }
    thread_local! {
        static KIND_CACHE: std::cell::RefCell<HashMap<u32,Option<Kind>>> =
            std::cell::RefCell::new(HashMap::new());
    }
    pub fn kind_of_pub(hwnd: HWND) -> Option<Kind> { kind_of(hwnd) }
    fn kind_of(hwnd: HWND) -> Option<Kind> {
        let mut pid=0u32;
        unsafe { GetWindowThreadProcessId(hwnd,Some(&mut pid)); }
        if pid==0 { return None; }
        if let Some(k)=KIND_CACHE.with(|c| c.borrow().get(&pid).copied()) { return k; }
        let k=kind_of_uncached(hwnd);
        KIND_CACHE.with(|c| { let mut c=c.borrow_mut();
            if c.len()>512 { c.clear(); } c.insert(pid,k); });
        k
    }
    fn kind_of_uncached(hwnd: HWND) -> Option<Kind> {
        match proc_name(hwnd)?.as_str(){
            "qq.exe"|"tim.exe"=>Some(Kind::Qq),
            "weixin.exe"|"wechat.exe"=>Some(Kind::Wechat),
            "wxwork.exe"=>Some(Kind::WxWork),
            "dingtalk.exe"|"dingtalkapp.exe"=>Some(Kind::Dingtalk),
            "outlook.exe"|"olk.exe"|"hxoutlook.exe"|"hxmail.exe"=>Some(Kind::Outlook),
            _=>None,
        }
    }

    pub fn run(tx: Sender<Vec<Notice>>) {
        unsafe {
            let class=wide("WDNotifyHook");
            unsafe extern "system" fn wnd_proc(h:HWND,m:u32,w:WPARAM,l:LPARAM)->LRESULT{
                DefWindowProcW(h,m,w,l)
            }
            let wc=WNDCLASSW{lpfnWndProc:Some(wnd_proc),
                lpszClassName:PCWSTR(class.as_ptr()),..Default::default()};
            RegisterClassW(&wc);
            let hwnd=match CreateWindowExW(WINDOW_EX_STYLE(0),PCWSTR(class.as_ptr()),
                PCWSTR::null(),WINDOW_STYLE(0x80000000),0,0,0,0,None,None,None,None){
                Ok(h)=>h,Err(_)=>return};
            log(&format!("hook window ok register={:?}",RegisterShellHookWindow(hwnd).as_bool()));
            let shell_msg=RegisterWindowMessageW(PCWSTR(wide("SHELLHOOK").as_ptr()));
            let mut active:HashMap<&'static str,(Notice,std::time::Instant)>=HashMap::new();
            let mut last_sent:Vec<Notice>=Vec::new();
            loop{
                // 100ms 超时轮询（QQ 延迟根治：旧 500ms+逐窗查进程名）：切过去即清除该应用提醒
                let mut msg=MSG::default();
                let r=MsgWaitForMultipleObjects(None,false,100,QS_ALLINPUT);
                if r==WAIT_OBJECT_0{
                    while PeekMessageW(&mut msg,None,0,0,PM_REMOVE).as_bool(){
                        if msg.message==shell_msg{
                            if msg.wParam.0==0x8006{log(&format!("shell FLASH proc={:?} kind={:?}",proc_name(HWND(msg.lParam.0 as *mut _)),kind_of(HWND(msg.lParam.0 as *mut _)).map(|k|k.key())));}
                            // HSHELL_FLASH=0x8006，lParam=闪烁窗口
                            if msg.wParam.0==0x8006{
                                let h=HWND(msg.lParam.0 as *mut _);
                                if let Some(k)=kind_of(h){
                                    if GetForegroundWindow()!=h{
                                        active.entry(k.key()).or_insert((Notice{kind:k,hwnd:msg.lParam.0},std::time::Instant::now()));
                                    }
                                }
                            }
                        }
                        let _=TranslateMessage(&msg);DispatchMessageW(&msg);
                    }
                }
                // 兜底轮询：QQ/微信标题未读标记（只判有无，不读/不记内容）
                unsafe extern "system" fn enum_cb(h:HWND,l:LPARAM)->BOOL{
                    let active=&mut *(l.0 as *mut HashMap<&'static str,(Notice,std::time::Instant)>);
                    if let Some(k)=kind_of(h){
                        let mut buf=[0u16;512];
                        let n=GetWindowTextW(h,&mut buf);
                        { let title=if n>0{String::from_utf16_lossy(&buf[..n as usize])}else{String::new()};
                            let unread=title.contains("条新消息")||title.contains("new message")
                                ||title.contains("未读")||title.to_lowercase().contains("unread")
                                ||(title.starts_with('(')&&title.contains(')'));
                            // 闪烁轮询兜底：不依赖标题（Outlook/QQ 闪烁窗标题常为空，
                            // 旧版 n>0 门槛把闪烁检测一起挡掉）
                            let mut wi=WINDOWINFO{cbSize:std::mem::size_of::<WINDOWINFO>() as u32,..Default::default()};
                            let flashing=GetWindowInfo(h,&mut wi).is_ok()
                                && wi.dwWindowStatus & 0x0002 != 0;
                            if (unread||flashing) && GetForegroundWindow()!=h{
                                if !active.contains_key(k.key()){
                                    log(&format!("fallback kind={} unread={unread} flashing={flashing}",k.key()));
                                }
                                active.entry(k.key()).or_insert((Notice{kind:k,hwnd:h.0 as isize},std::time::Instant::now()));
                            } }
                    }
                    BOOL(1)
                }
                let _=EnumWindows(Some(enum_cb),LPARAM(&mut active as *mut _ as isize));
                let fg=GetForegroundWindow();
                let fg_kind=kind_of(fg);
                // QQ 根治：QQ 闪烁的是临时聊天/提醒窗，闪完即销毁，旧版按
                // IsWindow 清除导致通知刚上岛就没了（日志 FLASH qq 抓到了却没生效）。
                // 改为：切到该应用任一窗口才清除，5 分钟兜底过期。
                active.retain(|_,(n,at)|{
                    fg_kind!=Some(n.kind) && at.elapsed()<std::time::Duration::from_secs(300)
                });
                let mut cur:Vec<Notice>=active.values().map(|(n,_)|*n).collect();
                cur.sort_by_key(|n|n.kind.key());
                let same=cur.len()==last_sent.len()&&cur.iter().zip(&last_sent)
                    .all(|(a,b)|a.kind==b.kind&&a.hwnd==b.hwnd);
                if !same{log(&format!("send notices={:?}",cur.iter().map(|n|n.kind.key()).collect::<Vec<_>>()));last_sent=cur.clone();if tx.send(cur).is_err(){return;}}
            }
        }
    }
}
