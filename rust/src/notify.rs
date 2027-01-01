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
#[derive(Clone, Debug)]
pub struct Notice { pub kind: Kind, pub hwnd: isize, pub sender: String }

#[cfg(not(windows))]
pub fn start(_tx: Sender<Vec<Notice>>) {}
#[cfg(not(windows))]
pub fn activate(_hwnd: isize) {}
#[cfg(not(windows))]
pub fn activate_kind(_kind: Kind, _hwnd: isize) {}
#[cfg(not(windows))]
pub fn clear_kind(_kind: Kind) {}

#[cfg(windows)]
pub fn activate(hwnd: isize) {
    use windows::Win32::Foundation::*;
    use windows::Win32::System::Threading::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        let h = HWND(hwnd as *mut _);
        if !IsWindow(h).as_bool() { return; }
        if IsIconic(h).as_bool() { let _ = ShowWindow(h, SW_RESTORE); }
        else if !IsWindowVisible(h).as_bool() { let _ = ShowWindow(h, SW_SHOW); }
        let fg = GetForegroundWindow();
        let cur = GetCurrentThreadId();
        let fg_tid = GetWindowThreadProcessId(fg, None);
        let tgt_tid = GetWindowThreadProcessId(h, None);
        let _ = AttachThreadInput(cur, fg_tid, true);
        let _ = AttachThreadInput(cur, tgt_tid, true);
        let _ = BringWindowToTop(h);
        let ok = SetForegroundWindow(h).as_bool();
        if !ok {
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
pub fn clear_kind(kind: Kind) { imp::clear_kind(kind); }

#[cfg(windows)]
pub fn activate_kind(kind: Kind, hwnd: isize) {
    // 点图标即已读：先清通知（toast 表+已读水位），再跳转
    clear_kind(kind);
    use windows::Win32::UI::WindowsAndMessaging::*;
    // 主窗评分选窗（类名/标题/尺寸/样式）：旧版按面积最大选，
    // QQ 黑屏辅助窗面积最大被选中打开空窗（Edward 实测）。
    if let Some(best)=imp::best_window(kind,hwnd) {
        imp::log(&format!("activate kind={} hwnd={best}",kind.key()));
        activate(best); return;
    }
    // 没有可信主窗：绝不乱 Show 隐藏辅助窗，拉起 exe 靠单实例唤出真主窗
    // QQ 已在运行还拉 exe 会弹登录窗（Edward 实测已登录也弹），宁可不动
    if kind==Kind::Qq && imp::exe_path_of_kind(kind).is_some() {
        imp::log("activate kind=qq no panel candidate, skip exe launch (login window)");
        return;
    }
    imp::log(&format!("activate kind={} no main window, launching exe",kind.key()));
    unsafe {
        use windows::Win32::UI::Shell::ShellExecuteW;
        let op:Vec<u16>="open\0".encode_utf16().collect();
        let exe=imp::exe_path_of_kind(kind).unwrap_or_else(||match kind{
            Kind::Dingtalk=>"DingTalk.exe".into(),Kind::WxWork=>"WXWork.exe".into(),
            Kind::Outlook=>"olk.exe".into(),Kind::Qq=>"QQ.exe".into(),
            Kind::Wechat=>"Weixin.exe".into()});
        let f:Vec<u16>=exe.encode_utf16().chain([0]).collect();
        let _=ShellExecuteW(None,windows::core::PCWSTR(op.as_ptr()),
            windows::core::PCWSTR(f.as_ptr()),windows::core::PCWSTR::null(),
            windows::core::PCWSTR::null(),SW_SHOWNORMAL);
    }
}

pub static WAKE: std::sync::OnceLock<eframe::egui::Context> = std::sync::OnceLock::new();
pub fn set_ctx(ctx: eframe::egui::Context) { let _ = WAKE.set(ctx); }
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
    pub fn exe_path_of_kind(kind: Kind) -> Option<String> {
        // Toolhelp 找该应用进程，QueryFullProcessImageNameW 取 exe 全路径
        use windows::Win32::System::Diagnostics::ToolHelp::*;
        use windows::Win32::System::Threading::*;
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
            let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut out = None;
            if Process32FirstW(snap, &mut e).is_ok() {
                loop {
                    let name = String::from_utf16_lossy(&e.szExeFile)
                        .trim_end_matches('\0').to_ascii_lowercase();
                    if kind_of_name(&name) == Some(kind) {
                        if let Ok(proc) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, e.th32ProcessID) {
                            let mut buf = [0u16; 1024];
                            let mut len = buf.len() as u32;
                            if QueryFullProcessImageNameW(proc, PROCESS_NAME_WIN32,
                                windows::core::PWSTR(buf.as_mut_ptr()), &mut len).is_ok() {
                                out = Some(String::from_utf16_lossy(&buf[..len as usize]));
                            }
                            let _ = windows::Win32::Foundation::CloseHandle(proc);
                        }
                        if out.is_some() { break; }
                    }
                    if Process32NextW(snap, &mut e).is_err() { break; }
                }
            }
            let _ = windows::Win32::Foundation::CloseHandle(snap);
            out
        }
    }
    pub fn kind_of_pub(hwnd: HWND) -> Option<Kind> { kind_of(hwnd) }

    // 主窗评分：类名/标题/尺寸/样式综合，面积不再说了算。
    // QQ 黑屏空窗特征：无标题、铺满屏幕、标准标题栏的辅助窗——重罚；
    // 真主窗：标题 QQ（或聊天窗标题）、尺寸 500~1600、带最小化/系统菜单。
    pub fn best_window(kind: Kind, notice_hwnd: isize) -> Option<isize> {
        unsafe extern "system" fn cb(w:HWND,l:LPARAM)->BOOL{
            let st=&mut *(l.0 as *mut (Kind,isize,Vec<(i32,isize,String)>));
            if kind_of(w)==Some(st.0) {
                if let Some((score,desc))=score_window(st.0,w,st.1) {
                    st.2.push((score,w.0 as isize,desc));
                }
            }
            BOOL(1)
        }
        let mut st:(Kind,isize,Vec<(i32,isize,String)>)=(kind,notice_hwnd,Vec::new());
        unsafe { let _=EnumWindows(Some(cb),LPARAM(&mut st as *mut _ as isize)); }
        st.2.sort_by(|a,b|b.0.cmp(&a.0));
        for (score,h,desc) in st.2.iter().take(5) {
            log(&format!("candidate kind={} score={score} hwnd={h} {desc}",kind.key()));
        }
        // 日志实证（2027-01-01）：QQ 候选全 vis=false iconic=false，
        // 1200x900/1413x1163 隐藏窗评分最高，硬 Show 打开的就是错窗/黑窗。
        // 只有可见或最小化的窗才可信；全隐藏时返回 None，拉 exe 靠
        // 单实例唤出真主窗，绝不乱 Show 隐藏辅助窗。
        if let Some((_,h,_))=st.2.iter().find(|(score,_,desc)|*score>=40
            && (desc.contains("vis=true")||desc.contains("iconic=true"))) {
            return Some(*h);
        }
        // 日志实证续（2027-01-01）：全隐藏时拉 QQ.exe 单实例唤出的是
        // 登录窗（已登录也弹），不能再拉 exe。候选里 564x1221 窄高窗
        // 是 QQ 主面板（收进托盘时隐藏），1200x900/1413x1163 是聊天/
        // 辅助窗，420x216 是登录窗。从未试过窄高主面板——优先 Show 它。
        // 通用规则：隐藏窗只 Show 窄高面板形（宽380~780高>=700标题命中），
        // 登录形小窗（高<400）永不选。
        for (score,h,desc) in &st.2 {
            // desc 含 "WxH"，解析尺寸
            let dims=desc.split_whitespace().find(|t|t.contains('x')
                && t.chars().next().map(|c|c.is_ascii_digit()).unwrap_or(false));
            if let Some(d)=dims {
                let mut it=d.split('x');
                let w: i32=it.next().and_then(|s|s.parse().ok()).unwrap_or(0);
                let ht: i32=it.next().and_then(|s|s.parse().ok()).unwrap_or(0);
                if *score>=40 && (380..=780).contains(&w) && ht>=700
                    && desc.contains("app_title=true") {
                    log(&format!("activate kind={} hidden panel hwnd={h} {w}x{ht}",kind.key()));
                    return Some(*h);
                }
            }
        }
        None
    }
    fn score_window(kind: Kind, w: HWND, notice_hwnd: isize) -> Option<(i32,String)> {
        unsafe {
            // 尺寸用 placement 正常矩形（最小化/隐藏时 rect 不可信）
            let mut pl=WINDOWPLACEMENT{length:std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()};
            let (mut width,mut height)=(0i32,0i32);
            if GetWindowPlacement(w,&mut pl).is_ok() {
                width=pl.rcNormalPosition.right-pl.rcNormalPosition.left;
                height=pl.rcNormalPosition.bottom-pl.rcNormalPosition.top;
            }
            if width<=0||height<=0 {
                let mut r=RECT::default();
                if GetWindowRect(w,&mut r).is_ok() { width=r.right-r.left; height=r.bottom-r.top; }
            }
            if width<200||height<150 { return None; } // 小辅助窗/提醒窗直接出局
            let style=GetWindowLongPtrW(w,GWL_STYLE) as u32;
            let ex=GetWindowLongPtrW(w,GWL_EXSTYLE) as u32;
            const WS_CHILD:u32=0x40000000; const WS_CAPTION:u32=0x00C00000;
            const WS_SYSMENU:u32=0x00080000; const WS_MINIMIZEBOX:u32=0x00020000;
            const WS_MAXIMIZEBOX:u32=0x00010000; const WS_POPUP:u32=0x80000000;
            const WS_EX_TOOLWINDOW:u32=0x00000080; const WS_EX_NOACTIVATE:u32=0x08000000;
            const WS_EX_APPWINDOW:u32=0x00040000;
            if style&WS_CHILD!=0 { return None; }
            if ex&WS_EX_TOOLWINDOW!=0 && ex&WS_EX_APPWINDOW==0 { return None; }
            if ex&WS_EX_NOACTIVATE!=0 { return None; }
            let mut cbuf=[0u16;256];
            let cn=GetClassNameW(w,&mut cbuf);
            let class=if cn>0{String::from_utf16_lossy(&cbuf[..cn as usize])}else{String::new()};
            let cl=class.to_lowercase();
            // 已知辅助窗类名出局
            if ["preview","tray","notify","tooltip","shadow","helper","messageonly",
                "candidate","ime","splash","updater","crash"].iter().any(|k|cl.contains(k)) {
                return None;
            }
            let mut tbuf=[0u16;256];
            let tn=GetWindowTextW(w,&mut tbuf);
            let title=if tn>0{String::from_utf16_lossy(&tbuf[..tn as usize])}else{String::new()};
            let mut score=0i32;
            if IsWindowVisible(w).as_bool() { score+=30; }
            if IsIconic(w).as_bool() { score+=25; } // 最小化的是真窗
            if style&WS_CAPTION!=0 { score+=10; }
            if style&WS_SYSMENU!=0 { score+=10; }
            if style&WS_MINIMIZEBOX!=0 { score+=15; }
            if style&WS_MAXIMIZEBOX!=0 { score+=5; }
            if style&WS_POPUP!=0 && style&WS_CAPTION==0 { score-=20; }
            if ex&WS_EX_APPWINDOW!=0 { score+=15; }
            if GetWindow(w,GW_OWNER).map(|o|!o.0.is_null()).unwrap_or(false) { score-=25; }
            // 尺寸合理性：主窗 400~1800 宽最佳；铺满全屏且无标题=黑屏辅助窗重罚
            let sw=GetSystemMetrics(SM_CXSCREEN); let sh=GetSystemMetrics(SM_CYSCREEN);
            if (400..=1800).contains(&width) && (300..=1400).contains(&height) { score+=25; }
            if width>sw*9/10 && height>sh*9/10 {
                if title.is_empty() { score-=80; } else { score-=10; }
            }
            if title.is_empty() { score-=35; }
            // 标题/类名加分（不记标题内容进日志，只记长度与是否命中应用名）
            let app_title=match kind{
                Kind::Qq=>title=="QQ"||title.starts_with("QQ")||title=="TIM",
                Kind::Wechat=>title.contains("微信")||title=="WeChat",
                Kind::WxWork=>title.contains("企业微信"),
                Kind::Dingtalk=>title.contains("钉钉")||title.contains("DingTalk"),
                Kind::Outlook=>title.contains("Outlook"),
            };
            if app_title { score+=50; }
            else if !title.is_empty() { score+=15; } // 聊天窗标题也算真窗
            let main_class=match kind{
                Kind::Qq=>cl=="chrome_widgetwin_1"||cl.contains("txguifoundation"),
                Kind::Wechat=>cl.contains("wechat")||cl=="chrome_widgetwin_1",
                _=>false,
            };
            if main_class { score+=20; }
            if w.0 as isize==notice_hwnd && score>=40 { score+=10; }
            Some((score,format!("class={class} title_len={} app_title={app_title} {width}x{height} vis={} iconic={}",
                title.chars().count(),IsWindowVisible(w).as_bool(),IsIconic(w).as_bool())))
        }
    }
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
    fn kind_of_name(name: &str) -> Option<Kind> {
        let n=name;
        match n{
            "qq.exe"|"tim.exe"=>Some(Kind::Qq),
            "weixin.exe"|"wechat.exe"=>Some(Kind::Wechat),
            "wxwork.exe"|"wecom.exe"=>Some(Kind::WxWork),
            "dingtalk.exe"|"dingtalkapp.exe"=>Some(Kind::Dingtalk),
            "outlook.exe"|"olk.exe"|"olkbg.exe"|"hxoutlook.exe"|"hxmail.exe"=>Some(Kind::Outlook),
            _ if n.contains("wxwork")||n.contains("wecom")=>Some(Kind::WxWork),
            _ if n.contains("dingtalk")||n.contains("dingding")=>Some(Kind::Dingtalk),
            _ if n.contains("weixin")||n.contains("wechat")=>Some(Kind::Wechat),
            _ if n.contains("outlook")||n.starts_with("olk")=>Some(Kind::Outlook),
            _=>None,
        }
    }
    fn kind_of_uncached(hwnd: HWND) -> Option<Kind> {
        // 保险匹配（Edward 没装钉钉/企微测不了）：精确名 + 关键词兜底，
        // 各版本进程名变体（DingTalkApp/WXWork/WeCom 等）都认；
        // 顺序要紧：wxwork 先于 wechat，防企业微信被误认微信
        let name=proc_name(hwnd)?;
        let k=kind_of_name(&name);
        if k.is_some() { log(&format!("proc match name={name} kind={}",k.unwrap().key())); }
        k
    }


    // 通知中心监听（合规）：看通知来自哪个应用（AUMID）+标题第一行发送者名字，不读正文。
    // 新版 Outlook 后台 olkBg 收邮件只发系统 toast、从不闪任务栏（日志实证零 FLASH），
    // QQ toast 也比任务栏闪烁早到——五家统一走这里提速，闪烁作兜底。
    pub static TOAST: std::sync::Mutex<Option<std::collections::HashMap<&'static str,(std::time::SystemTime,String)>>> =
        std::sync::Mutex::new(None);
    // QQ 系统级：通知中心真收到过 QQ toast 后，闪烁/标题兜底永久停用，
    // 只认新 toast 时间戳——打开 QQ 窗口不产生新 toast，永不误报
    pub static TOAST_QQ_SEEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    pub static TOAST_OK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    // 已读水位：切到该应用/点图标清除后，旧 toast 不得再塞回（Outlook 删不掉根因：
    // active 清了但 TOAST 表留 300s，下一轮 or_insert 又复活）
    pub static DISMISSED: std::sync::Mutex<Option<std::collections::HashMap<&'static str,std::time::SystemTime>>> =
        std::sync::Mutex::new(None);
    // 待清除队列：clear_kind 必须连 run 循环的 active 表一起清。
    // 旧版只清 TOAST+水位，active 里通知永存 → UI 的 dismissed_kinds
    // 永不释放，右键消除一次之后该应用新消息全被过滤（Edward 实测）。
    pub static PENDING_CLEAR: std::sync::Mutex<Vec<&'static str>> =
        std::sync::Mutex::new(Vec::new());
    pub fn clear_kind(kind: Kind) {
        if let Ok(mut g)=TOAST.lock(){ if let Some(m)=g.as_mut(){ m.remove(kind.key()); } }
        if let Ok(mut g)=DISMISSED.lock(){
            g.get_or_insert_with(Default::default).insert(kind.key(),std::time::SystemTime::now());
        }
        if let Ok(mut q)=PENDING_CLEAR.lock(){ if !q.contains(&kind.key()){ q.push(kind.key()); } }
        log(&format!("clear kind={}",kind.key()));
        if let Some(ctx)=WAKE.get(){ctx.request_repaint();}
    }
    fn kind_of_aumid(a:&str)->Option<Kind>{
        // AUMID 保险：钉钉/企微各版本 AUMID 不一（裸名/包名/中文名），
        // 关键词全覆盖；wxwork 必须先于 wechat 判
        let a=a.to_lowercase();
        if a.contains("outlook")||a.contains("olk")||a.contains("hxmail") {Some(Kind::Outlook)}
        else if a.contains("wxwork")||a.contains("wecom")||a.contains("work.weixin")||a.contains("企业微信") {Some(Kind::WxWork)}
        else if a.contains("dingtalk")||a.contains("dingding")||a.contains("钉钉") {Some(Kind::Dingtalk)}
        else if a.contains("weixin")||a.contains("wechat") {Some(Kind::Wechat)}
        // 日志实证：QQ 的 AUMID 就是裸 "QQ"，旧规则要求含 tencent 恒不匹配
        else if a=="qq"||a=="tim"||a.contains("tencent")||a.starts_with("qq.")||a.contains(".qq")||a.contains("qq!") {Some(Kind::Qq)}
        else {None}
    }
    fn toast_thread(){
        use windows::UI::Notifications::Management::*;
        use windows::UI::Notifications::*;
        let listener=match UserNotificationListener::Current(){Ok(l)=>l,Err(e)=>{log(&format!("toast listener err {e}"));return;}};
        match listener.RequestAccessAsync().and_then(|op|op.get()){
            Ok(st)=>{ if format!("{st:?}").contains("Allowed") { TOAST_OK.store(true,std::sync::atomic::Ordering::Relaxed); } log(&format!("toast access={st:?}")); },
            Err(e)=>log(&format!("toast access err {e}")),
        }
        let mut seen:std::collections::HashSet<u32>=std::collections::HashSet::new();
        let mut first=true; let mut logged_aumids:std::collections::HashSet<String>=std::collections::HashSet::new();
        loop{
            std::thread::sleep(std::time::Duration::from_millis(300));
            let notes=match listener.GetNotificationsAsync(NotificationKinds::Toast).and_then(|op|op.get()){
                Ok(n)=>n,Err(_)=>continue};
            let mut cur_ids=std::collections::HashSet::new(); let mut present_kinds:std::collections::HashSet<&'static str>=std::collections::HashSet::new();
            if let Ok(iter)=notes.First(){ loop{
                if let Ok(note)=iter.Current(){
                    let id=note.Id().unwrap_or(0); cur_ids.insert(id);
                    let aumid=note.AppInfo().and_then(|a|a.AppUserModelId())
                        .map(|s|s.to_string()).unwrap_or_default();
                    // 显示名通道（只看应用名不读内容）：AUMID 对不上时靠
                    // 「钉钉/企业微信/DingTalk/WeCom」显示名兜底
                    let disp=note.AppInfo().and_then(|a|a.DisplayInfo())
                        .and_then(|d|d.DisplayName()).map(|s|s.to_string()).unwrap_or_default();
                    if logged_aumids.insert(aumid.clone()){ log(&format!("toast aumid={aumid} app={disp}")); }
                    let kind=kind_of_aumid(&aumid).or_else(||kind_of_aumid(&disp));
                    if let Some(k)=kind{ present_kinds.insert(k.key()); }
                    if !first && !seen.contains(&id){
                        if let Some(k)=kind{
                            // toast 创建时间（100ns/1601 起）→ SystemTime；
                            // 右键消除后才被轮询到的旧 toast 不得复活，
                            // 消除之后新到的 toast 创建时间 > 水位，正常上岛
                            let created=note.CreationTime().ok().and_then(|dt|{
                                let unix=dt.UniversalTime/10_000_000-11_644_473_600;
                                if unix>0 { Some(std::time::UNIX_EPOCH+std::time::Duration::from_secs(unix as u64)) } else { None }
                            }).unwrap_or_else(std::time::SystemTime::now);
                            let dismissed=DISMISSED.lock().ok()
                                .and_then(|g|g.as_ref().and_then(|d|d.get(k.key()).copied()));
                            if dismissed.map(|d|created<=d).unwrap_or(false){
                                log(&format!("toast old skipped kind={}",k.key()));
                            } else {
                                // 发送者名字：只取 toast 标题第一行（名字/群名），
                                // 不读正文内容；Outlook 不取。截断防溢出在 UI 层再做
                                let sender=if k==Kind::Outlook { String::new() } else {
                                    note.Notification().ok()
                                        .and_then(|n|n.Visual().ok())
                                        .and_then(|v|v.Bindings().ok())
                                        .and_then(|b|b.First().ok())
                                        .and_then(|it|it.Current().ok())
                                        .and_then(|bind|bind.GetTextElements().ok())
                                        .and_then(|t|t.First().ok())
                                        .and_then(|it|it.Current().ok())
                                        .and_then(|el|el.Text().ok())
                                        .map(|t|t.to_string()).unwrap_or_default()
                                };
                                let sender: String = sender.trim().chars()
                                    .filter(|c|!c.is_control()).take(16).collect();
                                let sender = if ["QQ","微信","企业微信","钉钉","WeChat","DingTalk","TIM"].contains(&sender.as_str()) {
                                    String::new() } else { sender };
                                if k==Kind::Qq { TOAST_QQ_SEEN.store(true,std::sync::atomic::Ordering::Relaxed); }
                                log(&format!("toast new kind={} sender_len={}",k.key(),sender.chars().count()));
                                let mut g=TOAST.lock().unwrap();
                                g.get_or_insert_with(Default::default).insert(k.key(),(created,sender));
                                if let Some(ctx)=WAKE.get(){ctx.request_repaint();}
                            }
                        }
                    }
                }
                if !iter.MoveNext().unwrap_or(false){break;}
            }}
            // toast 已读同步：通知从中心消失（在 Outlook 里读了/划掉）→ 岛上同步清除
            if !first {
                if let Ok(mut g)=TOAST.lock(){
                    if let Some(m)=g.as_mut(){
                        let before=m.len();
                        m.retain(|k,_|present_kinds.contains(k));
                        if m.len()!=before{ log("toast sync cleared"); if let Some(ctx)=WAKE.get(){ctx.request_repaint();} }
                    }
                }
            }
            seen=cur_ids; first=false;
        }
    }
    pub fn run(tx: Sender<Vec<Notice>>) {
        std::thread::spawn(toast_thread);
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
            let mut last_enum=std::time::Instant::now()-std::time::Duration::from_secs(1);
            let mut flash_logged:HashMap<&'static str,std::time::Instant>=HashMap::new();
            // 已消除抑制：消除当前消息后，同一条未读的闪烁/标题不得立刻塞回；
            // 条件消失（读了）或新 toast 到达即解除，以后新消息照常上岛
            let mut suppressed:std::collections::HashSet<&'static str>=std::collections::HashSet::new();
            let mut prev_fg_kind: Option<Kind>=None;
            let mut fg_left: Option<(Kind,std::time::Instant)>=None;
            loop{
                if let Ok(mut q)=PENDING_CLEAR.lock(){
                    for key in q.drain(..){ active.remove(key); suppressed.insert(key); }
                }
                // 前台过滤：打开 QQ 时积压未读重闪，闪烁窗是临时窗≠前台主窗，
                // 旧版只比 hwnd 恒不相等→误报。按应用种类判前台，离开后 2.5s 宽限
                let fg_now=kind_of(GetForegroundWindow());
                if fg_now!=prev_fg_kind {
                    if let Some(pk)=prev_fg_kind { fg_left=Some((pk,std::time::Instant::now())); }
                    prev_fg_kind=fg_now;
                }
                let qq_system=TOAST_QQ_SEEN.load(std::sync::atomic::Ordering::Relaxed);
                let fg_block=|k:Kind| fg_now==Some(k)
                    || fg_left.map(|(lk,at)|lk==k && at.elapsed()<std::time::Duration::from_millis(2500)).unwrap_or(false)
                    || (k==Kind::Qq && qq_system);
                // 100ms 超时轮询（QQ 延迟根治：旧 500ms+逐窗查进程名）：切过去即清除该应用提醒
                let mut msg=MSG::default();
                let r=MsgWaitForMultipleObjects(None,false,50,QS_ALLINPUT);
                if r==WAIT_OBJECT_0{
                    while PeekMessageW(&mut msg,None,0,0,PM_REMOVE).as_bool(){
                        if msg.message==shell_msg{
                            // HSHELL_FLASH=0x8006，lParam=闪烁窗口；即时入列不等轮询枚举（QQ 延迟根治）
                            if msg.wParam.0==0x8006{
                                let h=HWND(msg.lParam.0 as *mut _);
                                if let Some(k)=kind_of(h){
                                    let now=std::time::Instant::now();
                                    if flash_logged.get(k.key()).map(|t|now.duration_since(*t)>std::time::Duration::from_secs(5)).unwrap_or(true){
                                        flash_logged.insert(k.key(),now);
                                        log(&format!("shell FLASH kind={}",k.key()));
                                    }
                                    if !fg_block(k) && !suppressed.contains(k.key()){
                                        active.entry(k.key()).or_insert((Notice{kind:k,hwnd:msg.lParam.0,sender:String::new()},now));
                                    }
                                }
                            }
                        }
                        let _=TranslateMessage(&msg);DispatchMessageW(&msg);
                    }
                }
                // 兜底轮询：QQ/微信标题未读标记（只判有无，不读/不记内容）
                unsafe extern "system" fn enum_cb(h:HWND,l:LPARAM)->BOOL{
                    let st=&mut *(l.0 as *mut (HashMap<&'static str,(Notice,std::time::Instant)>,
                        std::collections::HashSet<&'static str>,
                        std::collections::HashSet<&'static str>,Option<Kind>,bool,Option<Kind>));
                    let (active,suppressed,cond,fgk,qqsys,leftk)=(&mut st.0,&st.1,&mut st.2,st.3,st.4,st.5);
                    if let Some(k)=kind_of(h){
                        let mut buf=[0u16;512];
                        let n=GetWindowTextW(h,&mut buf);
                        { let title=if n>0{String::from_utf16_lossy(&buf[..n as usize])}else{String::new()};
                            let unread=title.contains("条新消息")||title.contains("新消息")||title.contains("消息提醒")||title.contains("new message")
                                ||title.contains("未读")||title.to_lowercase().contains("unread")
                                ||(title.starts_with('(')&&title.contains(')'));
                            // 闪烁轮询兜底：不依赖标题（Outlook/QQ 闪烁窗标题常为空，
                            // 旧版 n>0 门槛把闪烁检测一起挡掉）
                            let mut wi=WINDOWINFO{cbSize:std::mem::size_of::<WINDOWINFO>() as u32,..Default::default()};
                            let flashing=GetWindowInfo(h,&mut wi).is_ok()
                                && wi.dwWindowStatus & 0x0002 != 0;
                            if unread||flashing{ cond.insert(k.key()); }
                            if (unread||flashing) && fgk!=Some(k) && leftk!=Some(k) && !(k==Kind::Qq&&qqsys) && !suppressed.contains(k.key()){
                                if !active.contains_key(k.key()){
                                    log(&format!("fallback kind={} unread={unread} flashing={flashing}",k.key()));
                                }
                                active.entry(k.key()).or_insert((Notice{kind:k,hwnd:h.0 as isize,sender:String::new()},std::time::Instant::now()));
                            } }
                    }
                    BOOL(1)
                }
                if last_enum.elapsed()>=std::time::Duration::from_millis(500){
                    last_enum=std::time::Instant::now();
                    let leftk=fg_left.filter(|(_,at)|at.elapsed()<std::time::Duration::from_millis(2500)).map(|(k,_)|k);
                    let mut st: (HashMap<&'static str,(Notice,std::time::Instant)>,
                        std::collections::HashSet<&'static str>,
                        std::collections::HashSet<&'static str>,Option<Kind>,bool,Option<Kind>) =
                        (std::mem::take(&mut active),suppressed.clone(),
                        std::collections::HashSet::new(),fg_now,qq_system,leftk);
                    let _=EnumWindows(Some(enum_cb),LPARAM(&mut st as *mut _ as isize));
                    active=st.0;
                    // 未读/闪烁条件已消失（消息读了）→ 解除抑制，下条新消息正常上岛
                    suppressed.retain(|k|st.2.contains(k));
                }
                // 合并通知中心 toast（Outlook 主通道 / QQ 提速）
                if let Ok(mut g)=TOAST.lock(){
                    if let Some(m)=g.as_mut(){
                        m.retain(|_,(at,_)|at.elapsed().map(|e|e<std::time::Duration::from_secs(300)).unwrap_or(true));
                        let dismissed=DISMISSED.lock().ok()
                            .and_then(|g|g.as_ref().map(|d|d.clone())).unwrap_or_default();
                        for (key,(at,sender)) in m.iter(){
                            if dismissed.get(key).map(|d|at<=d).unwrap_or(false){ continue; }
                            // 消除之后新到的 toast = 真新消息，解除抑制照常上岛
                            suppressed.remove(key);
                            let kind=match *key{"qq"=>Kind::Qq,"wechat"=>Kind::Wechat,"wxwork"=>Kind::WxWork,"dingtalk"=>Kind::Dingtalk,_=>Kind::Outlook};
                            let e=active.entry(key).or_insert((Notice{kind,hwnd:0,sender:sender.clone()},std::time::Instant::now()));
                            if e.0.sender.is_empty() && !sender.is_empty() { e.0.sender=sender.clone(); }
                        }
                    }
                }
                let fg=GetForegroundWindow();
                let fg_kind=kind_of(fg);
                // QQ 根治：QQ 闪烁的是临时聊天/提醒窗，闪完即销毁，旧版按
                // IsWindow 清除导致通知刚上岛就没了（日志 FLASH qq 抓到了却没生效）。
                // 改为：切到该应用任一窗口才清除，5 分钟兜底过期。
                if let Some(k)=fg_kind{
                    if active.contains_key(k.key()){ clear_kind(k); }
                }
                active.retain(|_,(n,at)|{
                    fg_kind!=Some(n.kind) && at.elapsed()<std::time::Duration::from_secs(300)
                });
                let mut cur:Vec<Notice>=active.values().map(|(n,_)|n.clone()).collect();
                cur.sort_by_key(|n|match n.kind{Kind::Qq=>0,Kind::Wechat=>1,Kind::WxWork=>2,Kind::Dingtalk=>3,Kind::Outlook=>4}); // 固定顺序，防字母序插入时老图标换位跳动
                let same=cur.len()==last_sent.len()&&cur.iter().zip(&last_sent)
                    .all(|(a,b)|a.kind==b.kind&&a.hwnd==b.hwnd&&a.sender==b.sender);
                if !same{log(&format!("send notices={:?}",cur.iter().map(|n|n.kind.key()).collect::<Vec<_>>()));last_sent=cur.clone();if tx.send(cur).is_err(){return;} if let Some(ctx)=WAKE.get(){ctx.request_repaint();}}
            }
        }
    }
}
