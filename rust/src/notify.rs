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

#[cfg(windows)]
pub fn activate(hwnd: isize) {
    use windows::Win32::Foundation::*;
    use windows::Win32::System::Threading::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        let h = HWND(hwnd as *mut _);
        if !IsWindow(h).as_bool() { return; }
        if IsIconic(h).as_bool() { let _ = ShowWindow(h, SW_RESTORE); }
        // AttachThreadInput 绕过前台锁，保证点图标真能跳过去
        let fg = GetForegroundWindow();
        let cur = GetCurrentThreadId();
        let fg_tid = GetWindowThreadProcessId(fg, None);
        let tgt_tid = GetWindowThreadProcessId(h, None);
        let _ = AttachThreadInput(cur, fg_tid, true);
        let _ = AttachThreadInput(cur, tgt_tid, true);
        let _ = BringWindowToTop(h);
        let _ = SetForegroundWindow(h);
        let _ = AttachThreadInput(cur, tgt_tid, false);
        let _ = AttachThreadInput(cur, fg_tid, false);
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
    use windows::Win32::System::ProcessStatus::GetModuleBaseNameW;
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
    fn proc_name(hwnd: HWND) -> Option<String> {
        unsafe { let mut pid=0u32; GetWindowThreadProcessId(hwnd,Some(&mut pid));
            if pid==0||pid==GetCurrentProcessId(){return None;}
            let h=OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,false,pid).ok()?;
            let mut buf=[0u16;260]; let n=GetModuleBaseNameW(h,None,&mut buf);
            let _=CloseHandle(h); if n==0{return None;}
            Some(String::from_utf16_lossy(&buf[..n as usize]).to_lowercase()) }
    }
    fn kind_of(hwnd: HWND) -> Option<Kind> {
        unsafe {
            let mut pid=0u32; GetWindowThreadProcessId(hwnd,Some(&mut pid));
            if pid==0||pid==GetCurrentProcessId(){return None;}
            let h=OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,false,pid).ok()?;
            let mut buf=[0u16;260];
            let n=GetModuleBaseNameW(h,None,&mut buf);
            let _=CloseHandle(h);
            if n==0{return None;}
            let name=String::from_utf16_lossy(&buf[..n as usize]).to_lowercase();
            match name.as_str(){
                "qq.exe"|"tim.exe"=>Some(Kind::Qq),
                "weixin.exe"|"wechat.exe"=>Some(Kind::Wechat),
                "wxwork.exe"=>Some(Kind::WxWork),
                "dingtalk.exe"|"dingtalkapp.exe"=>Some(Kind::Dingtalk),
                "outlook.exe"|"olk.exe"=>Some(Kind::Outlook),
                _=>None,
            }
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
            let mut active:HashMap<&'static str,Notice>=HashMap::new();
            let mut last_sent:Vec<Notice>=Vec::new();
            loop{
                // 500ms 超时轮询前台：切过去即清除该应用提醒
                let mut msg=MSG::default();
                let r=MsgWaitForMultipleObjects(None,false,500,QS_ALLINPUT);
                if r==WAIT_OBJECT_0{
                    while PeekMessageW(&mut msg,None,0,0,PM_REMOVE).as_bool(){
                        if msg.message==shell_msg{
                            log(&format!("shell code={:#x} proc={:?}",msg.wParam.0,proc_name(HWND(msg.lParam.0 as *mut _))));
                            // HSHELL_FLASH=0x8006，lParam=闪烁窗口
                            if msg.wParam.0==0x8006{
                                let h=HWND(msg.lParam.0 as *mut _);
                                if let Some(k)=kind_of(h){
                                    if GetForegroundWindow()!=h{
                                        active.insert(k.key(),Notice{kind:k,hwnd:msg.lParam.0});
                                    }
                                }
                            }
                        }
                        let _=TranslateMessage(&msg);DispatchMessageW(&msg);
                    }
                }
                // 兜底轮询：QQ/微信标题未读标记（只判有无，不读/不记内容）
                unsafe extern "system" fn enum_cb(h:HWND,l:LPARAM)->BOOL{
                    let active=&mut *(l.0 as *mut HashMap<&'static str,Notice>);
                    if let Some(k)=kind_of(h){
                        let mut buf=[0u16;512];
                        let n=GetWindowTextW(h,&mut buf);
                        if n>0{ let title=String::from_utf16_lossy(&buf[..n as usize]);
                            let unread=title.contains("条新消息")||title.contains("new message")
                                ||(title.starts_with('(')&&title.contains(')'));
                            if unread && GetForegroundWindow()!=h{
                                active.insert(k.key(),Notice{kind:k,hwnd:h.0 as isize});
                            } }
                    }
                    BOOL(1)
                }
                let _=EnumWindows(Some(enum_cb),LPARAM(&mut active as *mut _ as isize));
                let fg=GetForegroundWindow();
                active.retain(|_,n|{
                    let h=HWND(n.hwnd as *mut _);
                    IsWindow(h).as_bool() && h!=fg
                });
                let mut cur:Vec<Notice>=active.values().copied().collect();
                cur.sort_by_key(|n|n.kind.key());
                let same=cur.len()==last_sent.len()&&cur.iter().zip(&last_sent)
                    .all(|(a,b)|a.kind==b.kind&&a.hwnd==b.hwnd);
                if !same{last_sent=cur.clone();if tx.send(cur).is_err(){return;}}
            }
        }
    }
}
