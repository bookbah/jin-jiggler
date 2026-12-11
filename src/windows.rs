use crate::{
    engine::ActivityStamp,
    movement::{CursorContext, ScreenBounds, ScreenPoint},
    shortcut::Shortcut,
};
use std::{
    cell::{Cell, OnceCell},
    io,
    mem::size_of,
    ptr::null_mut,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HINSTANCE, HWND, LPARAM,
            LRESULT, POINT, WPARAM,
        },
        Graphics::{
            Dwm::{
                DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
                DwmSetWindowAttribute,
            },
            Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint},
        },
        System::{
            LibraryLoader::GetModuleHandleW,
            RemoteDesktop::{
                NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification,
                WTSUnRegisterSessionNotification,
            },
            Threading::{CreateMutexW, GetCurrentThreadId},
        },
        UI::{
            Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, INPUT, INPUT_0, INPUT_MOUSE, MAPVK_VSC_TO_VK_EX, MOD_ALT,
                MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_MOVE,
                MOUSEEVENTF_VIRTUALDESK, MOUSEINPUT, MapVirtualKeyW, RegisterHotKey, SendInput,
                UnregisterHotKey, VK_CONTROL, VK_ESCAPE, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN,
                VK_MENU, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_TAB,
            },
            Shell::{
                NIF_INFO, NIF_REALTIME, NIIF_INFO, NIIF_NOSOUND, NIIF_RESPECT_QUIET_TIME,
                NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
            },
            WindowsAndMessaging::{
                CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
                FindWindowExW, GetForegroundWindow, GetMessageW, GetPhysicalCursorPos,
                GetSystemMetrics, GetWindowThreadProcessId, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT,
                LLKHF_UP, LLMHF_INJECTED, MB_ICONINFORMATION, MB_OK, MSG, MSLLHOOKSTRUCT,
                MessageBoxW, PostThreadMessageW, RegisterClassW, SM_CXVIRTUALSCREEN,
                SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SPI_GETHIGHCONTRAST,
                SetForegroundWindow, SetWindowsHookExW, SystemParametersInfoW, TranslateMessage,
                UnhookWindowsHookEx, UnregisterClassW, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_APP,
                WM_HOTKEY, WM_QUIT, WM_WTSSESSION_CHANGE, WNDCLASSW, WS_POPUP, WTS_SESSION_LOCK,
                WTS_SESSION_UNLOCK,
            },
        },
    },
    w,
};

const HOTKEY_ID: i32 = 1;
const ALTERNATE_HOTKEY_ID: i32 = 2;
const WM_UPDATE_SHORTCUT: u32 = WM_APP + 1;
const INPUT_WINDOW_CLASS: *const u16 = w!("JinJiggler.Input");
pub const OWN_MOVE_TAG: usize = 0x4A49_4E4A;

pub struct InstanceGuard(HANDLE);

impl InstanceGuard {
    pub fn acquire() -> io::Result<Option<Self>> {
        // The handle stays open as long as the application owns this instance.
        unsafe {
            let handle = CreateMutexW(std::ptr::null(), 0, w!("Local\\JinJiggler.App"));
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(handle);
                return Ok(None);
            }
            Ok(Some(Self(handle)))
        }
    }
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

pub fn show_message(message: &str) {
    let text: Vec<u16> = message.encode_utf16().chain([0]).collect();
    unsafe {
        MessageBoxW(
            null_mut(),
            text.as_ptr(),
            w!("Jin Jiggler"),
            MB_OK | MB_ICONINFORMATION,
        )
    };
}

pub fn bring_to_front(window: isize) {
    unsafe { SetForegroundWindow(window as HWND) };
}

pub fn notify_in_tray(movement_enabled: bool) {
    // Slint 1.19.1 registers the app's tray icon with this window class and icon ID.
    let window = unsafe {
        let thread = GetCurrentThreadId();
        let mut window = null_mut();
        loop {
            window = FindWindowExW(
                null_mut(),
                window,
                w!("SlintSystemTrayWindow"),
                std::ptr::null(),
            );
            if window.is_null() {
                return;
            }
            if GetWindowThreadProcessId(window, null_mut()) == thread {
                break window;
            }
        }
    };
    let mut notice = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: 1,
        uFlags: NIF_INFO | NIF_REALTIME,
        dwInfoFlags: NIIF_INFO | NIIF_NOSOUND | NIIF_RESPECT_QUIET_TIME,
        ..NOTIFYICONDATAW::default()
    };
    write_notice_text(
        &mut notice.szInfoTitle,
        "Jin Jiggler is still in the system tray",
    );
    write_notice_text(
        &mut notice.szInfo,
        if movement_enabled {
            "Mouse movement can continue in the background. Choose Exit in the tray menu to quit."
        } else {
            "Open Jin Jiggler or choose Exit from its system tray menu."
        },
    );
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &notice) };
}

fn write_notice_text(buffer: &mut [u16], text: &str) {
    let length = buffer.len() - 1;
    for (slot, code) in buffer[..length].iter_mut().zip(text.encode_utf16()) {
        *slot = code;
    }
}

pub fn style_window(window: isize) {
    let mut contrast = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..HIGHCONTRASTW::default()
    };
    unsafe {
        if SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.cbSize,
            (&raw mut contrast).cast(),
            0,
        ) == 0
            || contrast.dwFlags & HCF_HIGHCONTRASTON != 0
        {
            return;
        }
        // Older Windows versions keep their system caption for unsupported attributes.
        for (attribute, value) in [
            (DWMWA_USE_IMMERSIVE_DARK_MODE, 0_u32),
            (DWMWA_CAPTION_COLOR, 0x00E7_EEF4),
            (DWMWA_TEXT_COLOR, 0x0020_2728),
        ] {
            DwmSetWindowAttribute(
                window as HWND,
                attribute as u32,
                (&raw const value).cast(),
                size_of::<u32>() as u32,
            );
        }
    }
}

pub fn cursor_context() -> io::Result<CursorContext> {
    let mut point = POINT::default();
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..MONITORINFO::default()
    };
    // The manifest uses per-monitor DPI awareness, and all motion is in screen pixels.
    unsafe {
        if GetPhysicalCursorPos(&mut point) == 0 {
            return Err(io::Error::last_os_error());
        }
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        if monitor.is_null() || GetMonitorInfoW(monitor, &mut info) == 0 {
            return Err(io::Error::last_os_error());
        }
        let left = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let top = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let width = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let height = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        if width <= 0 || height <= 0 {
            return Err(io::Error::other("The virtual desktop is unavailable"));
        }
        Ok(CursorContext {
            point: ScreenPoint {
                x: point.x,
                y: point.y,
            },
            monitor: ScreenBounds {
                left: info.rcMonitor.left,
                top: info.rcMonitor.top,
                right: info.rcMonitor.right,
                bottom: info.rcMonitor.bottom,
            },
            desktop: ScreenBounds {
                left,
                top,
                right: left + width,
                bottom: top + height,
            },
        })
    }
}

pub fn move_cursor_to(point: ScreenPoint, desktop: ScreenBounds, tag: usize) -> io::Result<()> {
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: normalize_axis(point.x, desktop.left, desktop.right),
                dy: normalize_axis(point.y, desktop.top, desktop.bottom),
                dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                dwExtraInfo: tag,
                ..MOUSEINPUT::default()
            },
        },
    };
    // Target the center of the physical pixel so desktop normalization rounds reliably.
    if unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) } == 1 {
        Ok(())
    } else {
        Err(io::Error::other(
            "Windows did not accept the pointer movement",
        ))
    }
}

fn normalize_axis(point: i32, start: i32, end: i32) -> i32 {
    let span = i64::from(end) - i64::from(start);
    let offset = (i64::from(point) - i64::from(start)).clamp(0, span - 1);
    ((offset * 65_536 + 32_768) / span).min(65_535) as i32
}

#[derive(Clone, Copy)]
pub enum NativeEvent {
    Activity,
    Toggle(Shortcut),
    ShortcutInput(u64, ShortcutInput),
    Locked,
    Unavailable,
}

#[derive(Clone, Copy)]
pub enum ShortcutInput {
    Candidate(Shortcut),
    Unsupported,
    Cancel,
}

#[derive(Clone, Copy)]
pub struct ShortcutModifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub logo: bool,
}

fn shortcut_input(key: u32, modifiers: ShortcutModifiers) -> (ShortcutInput, bool) {
    let pass_to_windows = key == u32::from(VK_TAB) || modifiers.logo;
    let input = if pass_to_windows || key == u32::from(VK_ESCAPE) {
        ShortcutInput::Cancel
    } else {
        Shortcut::from_virtual_key(key, modifiers.ctrl, modifiers.alt, modifiers.shift)
            .map_or(ShortcutInput::Unsupported, ShortcutInput::Candidate)
    };
    (input, !pass_to_windows)
}

struct ShortcutCapture {
    window: isize,
    id: u64,
}

fn take_foreground_capture(
    capture: &Mutex<Option<ShortcutCapture>>,
    matches_id: impl FnOnce(u64) -> bool,
) -> Option<ShortcutCapture> {
    let mut pending = capture.try_lock().ok()?;
    let target = pending.as_ref()?;
    if target.window != unsafe { GetForegroundWindow() } as isize || !matches_id(target.id) {
        return None;
    }
    pending.take()
}

struct ActivitySignal {
    origin: Instant,
    ticks: AtomicU64,
    wake_for_activity: AtomicBool,
    wake_pending: AtomicBool,
    locked: AtomicBool,
}

impl ActivitySignal {
    fn new() -> Self {
        Self {
            origin: Instant::now(),
            ticks: AtomicU64::new(0),
            wake_for_activity: AtomicBool::new(false),
            wake_pending: AtomicBool::new(false),
            locked: AtomicBool::new(false),
        }
    }

    fn stamp(&self) -> Option<ActivityStamp> {
        let ticks = self.ticks.load(Ordering::Acquire);
        (ticks > 0).then(|| ActivityStamp {
            at: self.origin + Duration::from_nanos(ticks),
            sequence: ticks,
        })
    }

    fn record(&self) {
        // Both the hook and window can report activity within one clock tick.
        let now = self.origin.elapsed().as_nanos() as u64;
        if self.ticks.fetch_max(now, Ordering::Release) >= now {
            self.ticks.fetch_add(1, Ordering::Release);
        }
    }
}

struct HookState {
    activity: Arc<ActivitySignal>,
    notify: Box<dyn Fn(NativeEvent)>,
    capture: Arc<Mutex<Option<ShortcutCapture>>>,
    consumed_key: Cell<Option<u32>>,
}

thread_local! {
    static HOOK_STATE: OnceCell<HookState> = const { OnceCell::new() };
}

impl HookState {
    fn record_activity(&self) {
        self.activity.record();
        if self.activity.wake_for_activity.load(Ordering::Acquire)
            && !self.activity.wake_pending.swap(true, Ordering::AcqRel)
        {
            (self.notify)(NativeEvent::Activity);
        }
    }

    fn record_shortcut_input(&self, event: &KBDLLHOOKSTRUCT) -> bool {
        let key = event.vkCode;
        let released = event.flags & LLKHF_UP != 0;
        if self.consumed_key.get() == Some(key) {
            if released {
                self.consumed_key.set(None);
            }
            return true;
        }
        if released || self.consumed_key.get().is_some() || is_modifier_key(key) {
            return false;
        }

        // Consume a single input only if the user armed recording in the foreground Settings window.
        let Some(capture) = take_foreground_capture(&self.capture, |_| true) else {
            return false;
        };

        // The hook sees this key before its state changes. Read only the other, modifier keys.
        let key_is_down = |key| unsafe { GetAsyncKeyState(i32::from(key)) } < 0;
        let modifiers = ShortcutModifiers {
            ctrl: key_is_down(VK_CONTROL),
            alt: key_is_down(VK_MENU),
            shift: key_is_down(VK_SHIFT),
            logo: key_is_down(VK_LWIN) || key_is_down(VK_RWIN),
        };
        let (input, consume) = shortcut_input(key, modifiers);
        if consume {
            // Keep the recorded key out of Windows hotkey dispatch, including repeats and key-up.
            self.consumed_key.set(Some(key));
        }
        (self.notify)(NativeEvent::ShortcutInput(capture.id, input));
        consume
    }
}

fn is_modifier_key(key: u32) -> bool {
    matches!(
        key as u16,
        VK_CONTROL
            | VK_LCONTROL
            | VK_RCONTROL
            | VK_MENU
            | VK_LMENU
            | VK_RMENU
            | VK_SHIFT
            | VK_LSHIFT
            | VK_RSHIFT
            | VK_LWIN
            | VK_RWIN
    )
}

struct ShortcutRequest {
    shortcut: Shortcut,
    reply: mpsc::Sender<io::Result<()>>,
}

pub struct InputMonitor {
    thread_id: u32,
    worker: Option<JoinHandle<()>>,
    activity: Arc<ActivitySignal>,
    shortcut_requests: mpsc::Sender<ShortcutRequest>,
    shortcut_gate: Arc<Mutex<()>>,
    capture: Arc<Mutex<Option<ShortcutCapture>>>,
    pub shortcut_available: bool,
}

impl InputMonitor {
    pub fn start(
        shortcut: Shortcut,
        notify: impl Fn(NativeEvent) + Send + 'static,
    ) -> io::Result<Self> {
        let activity = Arc::new(ActivitySignal::new());
        let activity_for_thread = activity.clone();
        let (ready, ready_reply) = mpsc::sync_channel(1);
        let (shortcut_requests, requests) = mpsc::channel::<ShortcutRequest>();
        let shortcut_gate = Arc::new(Mutex::new(()));
        let worker_gate = shortcut_gate.clone();
        let capture = Arc::new(Mutex::new(None));
        let worker_capture = capture.clone();
        let worker = thread::Builder::new()
            .name("jin-jiggler-input".into())
            .spawn(move || {
                HOOK_STATE.with(|state| {
                    let _ = state.set(HookState {
                        activity: activity_for_thread,
                        notify: Box::new(notify),
                        capture: worker_capture,
                        consumed_key: Cell::new(None),
                    });
                });

                let mut registration = match Registration::new() {
                    Ok(registration) => registration,
                    Err(error) => {
                        let _ = ready.send(Err(error));
                        return;
                    }
                };
                let thread_id = unsafe { GetCurrentThreadId() };
                let shortcut_available = registration.replace_shortcut(shortcut).is_ok();
                if ready.send(Ok((thread_id, shortcut_available))).is_err() {
                    return;
                }
                // Registration and callbacks live on this thread until its message loop stops.
                let mut message = MSG::default();
                loop {
                    let result = unsafe { GetMessageW(&mut message, null_mut(), 0, 0) };
                    match result {
                        0 => break,
                        -1 => {
                            with_state(|state| (state.notify)(NativeEvent::Unavailable));
                            break;
                        }
                        _ if message.message == WM_UPDATE_SHORTCUT && message.hwnd.is_null() => {
                            let request = worker_gate
                                .lock()
                                .ok()
                                .and_then(|_gate| requests.try_recv().ok());
                            if let Some(request) = request {
                                let result = registration.replace_shortcut(request.shortcut);
                                let _ = request.reply.send(result);
                            }
                        }
                        _ if message.message == WM_HOTKEY
                            && message.hwnd == registration.window =>
                        {
                            if let Some(binding) = registration
                                .shortcut
                                .filter(|binding| binding.matches(&message))
                            {
                                with_state(|state| {
                                    let event = if let Some(capture) =
                                        take_foreground_capture(&state.capture, |_| true)
                                    {
                                        NativeEvent::ShortcutInput(
                                            capture.id,
                                            ShortcutInput::Candidate(binding.shortcut),
                                        )
                                    } else {
                                        NativeEvent::Toggle(binding.shortcut)
                                    };
                                    (state.notify)(event);
                                });
                            }
                        }
                        _ => unsafe {
                            TranslateMessage(&message);
                            DispatchMessageW(&message);
                        },
                    }
                }
            })?;

        match ready_reply.recv() {
            Ok(Ok((thread_id, shortcut_available))) => Ok(Self {
                thread_id,
                worker: Some(worker),
                activity,
                shortcut_requests,
                shortcut_gate,
                capture,
                shortcut_available,
            }),
            result => {
                let _ = worker.join();
                match result {
                    Ok(Err(error)) => Err(error),
                    _ => Err(io::Error::other(
                        "The Windows input monitor could not start",
                    )),
                }
            }
        }
    }

    pub fn begin_shortcut_capture(&self, window: isize, id: u64) -> bool {
        if let Ok(mut capture) = self.capture.lock() {
            *capture = Some(ShortcutCapture { window, id });
            true
        } else {
            false
        }
    }

    pub fn cancel_shortcut_capture(&self) {
        if let Ok(mut capture) = self.capture.lock() {
            *capture = None;
        }
    }

    pub fn record_focused_key(
        &self,
        id: u64,
        scancode: u32,
        released: bool,
        modifiers: ShortcutModifiers,
    ) -> Option<(ShortcutInput, bool)> {
        let key = unsafe { MapVirtualKeyW(scancode, MAPVK_VSC_TO_VK_EX) };
        if is_modifier_key(key) {
            return None;
        }
        let (input, consume) = shortcut_input(key, modifiers);
        // A registered hotkey can keep the press out of this window. Windows still delivers its release.
        if released && !matches!(input, ShortcutInput::Candidate(_)) {
            return None;
        }
        take_foreground_capture(&self.capture, |pending| pending == id)?;
        Some((input, consume))
    }

    pub fn replace_shortcut(&mut self, shortcut: Shortcut) -> io::Result<()> {
        let unavailable = || io::Error::other("Windows input monitor is unavailable");
        let (reply, response) = mpsc::channel();
        {
            // Post first so a failed wake can never leave a pending rebind to be applied later.
            let _gate = self.shortcut_gate.lock().map_err(|_| unavailable())?;
            if unsafe { PostThreadMessageW(self.thread_id, WM_UPDATE_SHORTCUT, 0, 0) } == 0 {
                return Err(io::Error::last_os_error());
            }
            self.shortcut_requests
                .send(ShortcutRequest { shortcut, reply })
                .map_err(|_| unavailable())?;
        }
        response.recv().map_err(|_| unavailable())??;
        self.shortcut_available = true;
        Ok(())
    }

    pub fn is_running(&self) -> bool {
        self.worker
            .as_ref()
            .is_some_and(|worker| !worker.is_finished())
    }

    pub fn is_locked(&self) -> bool {
        self.activity.locked.load(Ordering::Acquire)
    }

    pub fn latest_activity(&self) -> Option<ActivityStamp> {
        self.activity.stamp()
    }

    pub fn record_window_activity(&self) {
        self.activity.record();
    }

    pub fn wake_for_activity(&self, enabled: bool) {
        self.activity
            .wake_for_activity
            .store(enabled, Ordering::Release);
    }

    pub fn acknowledge_activity(&self) {
        self.activity.wake_pending.store(false, Ordering::Release);
    }
}

impl Drop for InputMonitor {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            if !worker.is_finished() {
                unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0) };
            }
            let _ = worker.join();
        }
    }
}

struct Registration {
    instance: HINSTANCE,
    window: HWND,
    mouse: HHOOK,
    keyboard: HHOOK,
    session_notifications: bool,
    shortcut: Option<RegisteredShortcut>,
}

#[derive(Clone, Copy)]
struct RegisteredShortcut {
    id: i32,
    shortcut: Shortcut,
}

impl RegisteredShortcut {
    fn matches(self, message: &MSG) -> bool {
        let key_data = message.lParam as u32;
        let modifiers = key_data & 0xffff & !MOD_NOREPEAT;
        message.wParam == self.id as usize
            && modifiers == shortcut_modifiers(self.shortcut)
            && key_data >> 16 == self.shortcut.virtual_key()
    }
}

fn shortcut_modifiers(shortcut: Shortcut) -> u32 {
    (u32::from(shortcut.ctrl) * MOD_CONTROL)
        | (u32::from(shortcut.alt) * MOD_ALT)
        | (u32::from(shortcut.shift) * MOD_SHIFT)
}

impl Registration {
    fn new() -> io::Result<Self> {
        // Create a private window for the hotkey and the current session's lock notifications.
        unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            let class = WNDCLASSW {
                hInstance: instance,
                lpfnWndProc: Some(input_window_proc),
                lpszClassName: INPUT_WINDOW_CLASS,
                ..WNDCLASSW::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err(io::Error::last_os_error());
            }

            let mut registration = Self {
                instance,
                window: null_mut(),
                mouse: null_mut(),
                keyboard: null_mut(),
                session_notifications: false,
                shortcut: None,
            };
            registration.window = CreateWindowExW(
                0,
                INPUT_WINDOW_CLASS,
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                instance,
                std::ptr::null(),
            );
            if registration.window.is_null() {
                return Err(io::Error::last_os_error());
            }

            registration.mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), instance, 0);
            if registration.mouse.is_null() {
                return Err(io::Error::last_os_error());
            }
            registration.keyboard =
                SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), instance, 0);
            if registration.keyboard.is_null() {
                return Err(io::Error::last_os_error());
            }
            registration.session_notifications =
                WTSRegisterSessionNotification(registration.window, NOTIFY_FOR_THIS_SESSION) != 0;
            if !registration.session_notifications {
                return Err(io::Error::last_os_error());
            }
            Ok(registration)
        }
    }

    fn replace_shortcut(&mut self, shortcut: Shortcut) -> io::Result<()> {
        if self
            .shortcut
            .is_some_and(|binding| binding.shortcut == shortcut)
        {
            return Ok(());
        }
        let id = if self.shortcut.is_some_and(|binding| binding.id == HOTKEY_ID) {
            ALTERNATE_HOTKEY_ID
        } else {
            HOTKEY_ID
        };
        // Keep the current registration until Windows accepts the replacement.
        unsafe {
            if RegisterHotKey(
                self.window,
                id,
                shortcut_modifiers(shortcut) | MOD_NOREPEAT,
                shortcut.virtual_key(),
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            if let Some(current) = self.shortcut
                && UnregisterHotKey(self.window, current.id) == 0
            {
                let error = io::Error::last_os_error();
                UnregisterHotKey(self.window, id);
                return Err(error);
            }
        }
        self.shortcut = Some(RegisteredShortcut { id, shortcut });
        Ok(())
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        unsafe {
            if let Some(binding) = self.shortcut {
                UnregisterHotKey(self.window, binding.id);
            }
            if self.session_notifications {
                WTSUnRegisterSessionNotification(self.window);
            }
            if !self.keyboard.is_null() {
                UnhookWindowsHookEx(self.keyboard);
            }
            if !self.mouse.is_null() {
                UnhookWindowsHookEx(self.mouse);
            }
            if !self.window.is_null() {
                DestroyWindow(self.window);
            }
            UnregisterClassW(INPUT_WINDOW_CLASS, self.instance);
        }
    }
}

fn with_state(action: impl FnOnce(&HookState)) {
    HOOK_STATE.with(|slot| {
        if let Some(state) = slot.get() {
            action(state);
        }
    });
}

fn is_own_movement(flags: u32, tag: usize) -> bool {
    flags & LLMHF_INJECTED != 0 && tag == OWN_MOVE_TAG
}

unsafe extern "system" fn mouse_proc(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // Win32 supplies an MSLLHOOKSTRUCT for HC_ACTION, valid until the callback returns.
        let event = unsafe { &*(data as *const MSLLHOOKSTRUCT) };
        if !is_own_movement(event.flags, event.dwExtraInfo) {
            with_state(HookState::record_activity);
        }
    }
    unsafe { CallNextHookEx(null_mut(), code, message, data) }
}

unsafe extern "system" fn keyboard_proc(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let handled = HOOK_STATE.with(|slot| {
            slot.get().is_some_and(|state| {
                state.record_activity();
                // Win32 supplies a KBDLLHOOKSTRUCT for HC_ACTION.
                state.record_shortcut_input(unsafe { &*(data as *const KBDLLHOOKSTRUCT) })
            })
        });
        if handled {
            return 1;
        }
    }
    unsafe { CallNextHookEx(null_mut(), code, message, data) }
}

unsafe extern "system" fn input_window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_WTSSESSION_CHANGE if wparam == WTS_SESSION_LOCK as usize => {
            with_state(|state| {
                state.activity.locked.store(true, Ordering::Release);
                (state.notify)(NativeEvent::Locked);
            });
            0
        }
        WM_WTSSESSION_CHANGE if wparam == WTS_SESSION_UNLOCK as usize => {
            with_state(|state| state.activity.locked.store(false, Ordering::Release));
            0
        }
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_only_our_injected_mouse_events() {
        assert!(is_own_movement(LLMHF_INJECTED, OWN_MOVE_TAG));
        assert!(!is_own_movement(0, OWN_MOVE_TAG));
        assert!(!is_own_movement(LLMHF_INJECTED, 7));
    }

    #[test]
    fn normalizes_screen_pixels_with_negative_origin() {
        assert_eq!(normalize_axis(-1920, -1920, 1920), 8);
        assert_eq!(normalize_axis(0, -1920, 1920), 32_776);
        assert_eq!(normalize_axis(1919, -1920, 1920), 65_527);
    }

    #[test]
    #[ignore = "requires the interactive Windows desktop and briefly moves the cursor by 2 px"]
    fn sendinput_moves_and_only_external_input_counts_as_activity() {
        let monitor = InputMonitor::start(Shortcut::default(), |_| {}).unwrap();
        let original = cursor_context().unwrap();
        let dx = if original.point.x + 2 < original.monitor.right {
            2
        } else {
            -2
        };
        let target = ScreenPoint {
            x: original.point.x + dx,
            y: original.point.y,
        };
        let before = monitor.latest_activity();

        move_cursor_to(target, original.desktop, OWN_MOVE_TAG).unwrap();
        thread::sleep(Duration::from_millis(40));
        let moved = cursor_context().unwrap().point;
        let own_activity = monitor.latest_activity();
        if moved == target {
            move_cursor_to(original.point, original.desktop, 0).unwrap();
        }
        assert_eq!(moved, target);
        assert_eq!(own_activity, before);

        for _ in 0..20 {
            if monitor.latest_activity() != before {
                assert_eq!(cursor_context().unwrap().point, original.point);
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("The external mouse event did not reach the activity monitor");
    }
}
