// language: Rust, file: src/core/tray.rs, target: Windows, Cargo
use std::sync::mpsc::{self, Receiver, Sender};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    ShowWindow,
    Quit,
}

#[cfg(windows)]
mod win_impl {
    use super::TrayCommand;
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicIsize, Ordering};
    use std::sync::mpsc::Sender;
    use std::thread;

    type Hwnd = isize;
    type Hinstance = isize;
    type Hicon = isize;
    type Hmenu = isize;
    type Hcursor = isize;
    type Hbrush = isize;
    type Wparam = usize;
    type Lparam = isize;
    type Lresult = isize;

    const WM_USER: u32 = 0x0400;
    const WM_TRAYICON: u32 = WM_USER + 1;
    const WM_TRAY_QUIT: u32 = WM_USER + 2;
    const WM_NULL: u32 = 0x0000;
    const WM_DESTROY: u32 = 0x0002;
    const WM_COMMAND: u32 = 0x0111;
    const WM_LBUTTONUP: u32 = 0x0202;
    const WM_LBUTTONDBLCLK: u32 = 0x0203;
    const WM_RBUTTONUP: u32 = 0x0205;

    const NIM_ADD: u32 = 0x0000_0000;
    const NIM_MODIFY: u32 = 0x0000_0001;
    const NIM_DELETE: u32 = 0x0000_0002;
    const NIF_MESSAGE: u32 = 0x0000_0001;
    const NIF_ICON: u32 = 0x0000_0002;
    const NIF_TIP: u32 = 0x0000_0004;
    const NIF_INFO: u32 = 0x0000_0010;
    const NIIF_INFO: u32 = 0x0000_0001;

    const MF_STRING: u32 = 0x0000_0000;
    const MF_SEPARATOR: u32 = 0x0000_0800;
    const TPM_RIGHTALIGN: u32 = 0x0008;
    const TPM_BOTTOMALIGN: u32 = 0x0020;
    const TPM_NONOTIFY: u32 = 0x0080;
    const TPM_RETURNCMD: u32 = 0x0100;

    const ID_SHOW: usize = 1001;
    const ID_QUIT: usize = 1002;

    const IMAGE_ICON: u32 = 1;
    const LR_DEFAULTCOLOR: u32 = 0x0000_0000;
    const IDI_APPLICATION: *const u16 = 32512 as *const u16;

    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct Msg {
        hwnd: Hwnd,
        message: u32,
        wparam: Wparam,
        lparam: Lparam,
        time: u32,
        pt: Point,
        lprivate: u32,
    }

    #[repr(C)]
    struct WndClassW {
        style: u32,
        lpfn_wnd_proc: unsafe extern "system" fn(Hwnd, u32, Wparam, Lparam) -> Lresult,
        cb_cls_extra: i32,
        cb_wnd_extra: i32,
        h_instance: Hinstance,
        h_icon: Hicon,
        h_cursor: Hcursor,
        hbr_background: Hbrush,
        lpsz_menu_name: *const u16,
        lpsz_class_name: *const u16,
    }

    #[repr(C)]
    struct NotifyIconDataW {
        cb_size: u32,
        hwnd: Hwnd,
        u_id: u32,
        u_flags: u32,
        u_callback_message: u32,
        h_icon: Hicon,
        sz_tip: [u16; 128],
        dw_state: u32,
        dw_state_mask: u32,
        sz_info: [u16; 256],
        u_timeout_or_version: u32,
        sz_info_title: [u16; 64],
        dw_info_flags: u32,
        guid_item: [u8; 16],
        h_balloon_icon: Hicon,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn RegisterClassW(lp_wnd_class: *const WndClassW) -> u16;
        fn CreateWindowExW(
            dw_ex_style: u32,
            lp_class_name: *const u16,
            lp_window_name: *const u16,
            dw_style: u32,
            x: i32,
            y: i32,
            n_width: i32,
            n_height: i32,
            hwnd_parent: Hwnd,
            h_menu: Hmenu,
            h_instance: Hinstance,
            lp_param: *mut c_void,
        ) -> Hwnd;
        fn DefWindowProcW(hwnd: Hwnd, msg: u32, wparam: Wparam, lparam: Lparam) -> Lresult;
        fn GetMessageW(lp_msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32) -> i32;
        fn TranslateMessage(lp_msg: *const Msg) -> i32;
        fn DispatchMessageW(lp_msg: *const Msg) -> Lresult;
        fn PostMessageW(hwnd: Hwnd, msg: u32, wparam: Wparam, lparam: Lparam) -> i32;
        fn PostQuitMessage(exit_code: i32);
        fn DestroyWindow(hwnd: Hwnd) -> i32;
        fn CreatePopupMenu() -> Hmenu;
        fn AppendMenuW(h_menu: Hmenu, u_flags: u32, u_id_new_item: usize, lp_new_item: *const u16) -> i32;
        fn TrackPopupMenu(
            h_menu: Hmenu,
            u_flags: u32,
            x: i32,
            y: i32,
            n_reserved: i32,
            hwnd: Hwnd,
            prc_rect: *const c_void,
        ) -> i32;
        fn DestroyMenu(h_menu: Hmenu) -> i32;
        fn GetCursorPos(lp_point: *mut Point) -> i32;
        fn SetForegroundWindow(hwnd: Hwnd) -> i32;
        fn LoadIconW(h_instance: Hinstance, lp_icon_name: *const u16) -> Hicon;
        fn LoadImageW(
            h_inst: Hinstance,
            name: *const u16,
            img_type: u32,
            cx: i32,
            cy: i32,
            fu_load: u32,
        ) -> Hicon;
        fn MessageBeep(u_type: u32) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(lp_module_name: *const u16) -> Hinstance;
    }

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn Shell_NotifyIconW(dw_message: u32, lp_data: *mut NotifyIconDataW) -> i32;
    }

    static TRAY_TX: OnceLock<Sender<TrayCommand>> = OnceLock::new();
    static TRAY_HWND: AtomicIsize = AtomicIsize::new(0);

    fn to_wide_null(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn copy_wide(dst: &mut [u16], s: &str) {
        dst.fill(0);
        let max_len = dst.len().saturating_sub(1);
        for (slot, ch) in dst.iter_mut().take(max_len).zip(s.encode_utf16()) {
            *slot = ch;
        }
    }

    fn zeroed_nid(hwnd: Hwnd) -> NotifyIconDataW {
        NotifyIconDataW {
            cb_size: std::mem::size_of::<NotifyIconDataW>() as u32,
            hwnd,
            u_id: 1,
            u_flags: 0,
            u_callback_message: WM_TRAYICON,
            h_icon: 0,
            sz_tip: [0; 128],
            dw_state: 0,
            dw_state_mask: 0,
            sz_info: [0; 256],
            u_timeout_or_version: 6000,
            sz_info_title: [0; 64],
            dw_info_flags: 0,
            guid_item: [0; 16],
            h_balloon_icon: 0,
        }
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: Hwnd,
        msg: u32,
        wparam: Wparam,
        lparam: Lparam,
    ) -> Lresult {
        match msg {
            WM_TRAYICON => {
                let event = (lparam as u32) & 0xFFFF;
                if event == WM_LBUTTONUP || event == WM_LBUTTONDBLCLK {
                    if let Some(tx) = TRAY_TX.get() {
                        let _ = tx.send(TrayCommand::ShowWindow);
                    }
                } else if event == WM_RBUTTONUP {
                    unsafe {
                        let menu = CreatePopupMenu();
                        if menu != 0 {
                            let show_lbl = to_wide_null("Pencereyi Göster");
                            let quit_lbl = to_wide_null("Çıkış");
                            AppendMenuW(menu, MF_STRING, ID_SHOW, show_lbl.as_ptr());
                            AppendMenuW(menu, MF_SEPARATOR, 0, null());
                            AppendMenuW(menu, MF_STRING, ID_QUIT, quit_lbl.as_ptr());

                            let mut pt = Point { x: 0, y: 0 };
                            GetCursorPos(&mut pt);
                            SetForegroundWindow(hwnd);
                            let cmd = TrackPopupMenu(
                                menu,
                                TPM_RIGHTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD | TPM_NONOTIFY,
                                pt.x,
                                pt.y,
                                0,
                                hwnd,
                                null(),
                            );
                            // MSDN: required so the popup menu dismisses cleanly on outside click
                            PostMessageW(hwnd, WM_NULL, 0, 0);
                            DestroyMenu(menu);
                            if cmd as usize == ID_SHOW {
                                if let Some(tx) = TRAY_TX.get() {
                                    let _ = tx.send(TrayCommand::ShowWindow);
                                }
                            } else if cmd as usize == ID_QUIT
                                && let Some(tx) = TRAY_TX.get()
                            {
                                let _ = tx.send(TrayCommand::Quit);
                            }
                        }
                    }
                }
                0
            }
            WM_COMMAND => {
                let id = wparam & 0xFFFF;
                if id == ID_SHOW {
                    if let Some(tx) = TRAY_TX.get() {
                        let _ = tx.send(TrayCommand::ShowWindow);
                    }
                } else if id == ID_QUIT
                    && let Some(tx) = TRAY_TX.get()
                {
                    let _ = tx.send(TrayCommand::Quit);
                }
                0
            }
            WM_TRAY_QUIT => {
                unsafe {
                    DestroyWindow(hwnd);
                }
                0
            }
            WM_DESTROY => {
                unsafe {
                    let mut nid = zeroed_nid(hwnd);
                    Shell_NotifyIconW(NIM_DELETE, &mut nid);
                    PostQuitMessage(0);
                }
                0
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    pub fn spawn_tray(tx: Sender<TrayCommand>) {
        let _ = TRAY_TX.set(tx);
        thread::spawn(|| unsafe {
            let hinst = GetModuleHandleW(null());
            let class_name = to_wide_null("ToriiBatchTrayHiddenClass");
            let wc = WndClassW {
                style: 0,
                lpfn_wnd_proc: wnd_proc,
                cb_cls_extra: 0,
                cb_wnd_extra: 0,
                h_instance: hinst,
                h_icon: 0,
                h_cursor: 0,
                hbr_background: 0,
                lpsz_menu_name: null(),
                lpsz_class_name: class_name.as_ptr(),
            };
            RegisterClassW(&wc);

            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                class_name.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                hinst,
                null_mut(),
            );
            if hwnd == 0 {
                return;
            }
            TRAY_HWND.store(hwnd, Ordering::SeqCst);

            // Load embedded custom Torii Gate icon (ID 1 from app.rc), fallback to default app icon
            #[allow(clippy::manual_dangling_ptr)]
            let res_id = 1 as *const u16;
            let mut hicon = LoadImageW(hinst, res_id, IMAGE_ICON, 32, 32, LR_DEFAULTCOLOR);
            if hicon == 0 {
                hicon = LoadIconW(0, IDI_APPLICATION);
            }

            let mut nid = zeroed_nid(hwnd);
            nid.u_flags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            nid.h_icon = hicon;
            copy_wide(&mut nid.sz_tip, "ToriiBatch — Rust Edition");
            Shell_NotifyIconW(NIM_ADD, &mut nid);

            let mut msg: Msg = std::mem::zeroed();
            while GetMessageW(&mut msg, 0, 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            TRAY_HWND.store(0, Ordering::SeqCst);
        });
    }

    pub fn notify_native(title: &str, body: &str, with_sound: bool) {
        unsafe {
            if with_sound {
                let _ = MessageBeep(0x0000_0000);
            }
            let hwnd = TRAY_HWND.load(Ordering::SeqCst);
            if hwnd == 0 {
                return;
            }
            let mut nid = zeroed_nid(hwnd);
            nid.u_flags = NIF_INFO;
            nid.dw_info_flags = NIIF_INFO;
            copy_wide(&mut nid.sz_info_title, title);
            copy_wide(&mut nid.sz_info, body);
            Shell_NotifyIconW(NIM_MODIFY, &mut nid);
        }
    }

    pub fn shutdown_tray() {
        let hwnd = TRAY_HWND.swap(0, Ordering::SeqCst);
        if hwnd != 0 {
            unsafe {
                let mut nid = zeroed_nid(hwnd);
                Shell_NotifyIconW(NIM_DELETE, &mut nid);
                // DestroyWindow MUST run on the window's owning thread
                PostMessageW(hwnd, WM_TRAY_QUIT, 0, 0);
            }
        }
    }
}

pub struct TrayHandle;

impl TrayHandle {
    pub fn start() -> (Self, Receiver<TrayCommand>) {
        let (tx, rx): (Sender<TrayCommand>, Receiver<TrayCommand>) = mpsc::channel();
        #[cfg(windows)]
        win_impl::spawn_tray(tx);
        #[cfg(not(windows))]
        let _ = tx;
        (Self, rx)
    }

    pub fn notify(&self, title: &str, body: &str, with_sound: bool) {
        #[cfg(windows)]
        win_impl::notify_native(title, body, with_sound);
        #[cfg(not(windows))]
        let _ = (title, body, with_sound);
    }

    pub fn shutdown(&self) {
        #[cfg(windows)]
        win_impl::shutdown_tray();
    }
}

impl Drop for TrayHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}
