//! Small Win32 shell for the first audible Windows smoke check.
//!
//! The one-second tone uses PlaySound only as a short bring-up probe. That
//! legacy waveform API is not the planned real-time engine; the production
//! audio path still needs a Windows-tested WASAPI implementation.

use std::{
    ffi::c_void,
    mem,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    ptr::{null, null_mut},
    sync::{Arc, Mutex},
    thread,
};

use crate::HostSession;

type Hwnd = *mut c_void;
type Hinstance = *mut c_void;
type Hcursor = *mut c_void;
type Hicon = *mut c_void;
type Hbrush = *mut c_void;
type Hmenu = *mut c_void;
type Hdc = *mut c_void;
type Lresult = isize;
type Wparam = usize;
type Lparam = isize;

const CLASS_NAME: &str = "MaustudioMinimalWindow";
const WINDOW_TITLE: &str = "Maustudio - Sky Wave";
const NEW_ID: usize = 1001;
const OPEN_ID: usize = 1002;
const SAVE_ID: usize = 1003;
const EXPORT_ID: usize = 1004;
const PLAY_ID: usize = 1005;
const TIMELINE_ID: usize = 1100;

const CS_VREDRAW: u32 = 0x0001;
const CS_HREDRAW: u32 = 0x0002;
const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_CHILD: u32 = 0x4000_0000;
const WS_TABSTOP: u32 = 0x0001_0000;
const WS_BORDER: u32 = 0x0080_0000;
const SS_OWNERDRAW: u32 = 0x0000_000D;
const WM_DESTROY: u32 = 0x0002;
const WM_DRAWITEM: u32 = 0x002B;
const WM_COMMAND: u32 = 0x0111;
const WM_APP: u32 = 0x8000;
const WM_AUDIO_DONE: u32 = WM_APP + 1;
const BN_CLICKED: usize = 0;
const GWLP_USERDATA: i32 = -21;
const CW_USEDEFAULT: i32 = 0x8000_0000u32 as i32;
const SW_SHOW: i32 = 5;
const IDC_ARROW: usize = 32512;
const COLOR_WINDOW: usize = 5;
const DT_SINGLELINE: u32 = 0x0000_0020;
const DT_VCENTER: u32 = 0x0000_0004;
const TRANSPARENT: i32 = 1;
const OFN_HIDEREADONLY: u32 = 0x0000_0004;
const OFN_NOCHANGEDIR: u32 = 0x0000_0008;
const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
const OFN_EXPLORER: u32 = 0x0008_0000;

const SAMPLE_RATE: u32 = 48_000;
const SAMPLE_FRAMES: usize = SAMPLE_RATE as usize;
const TONE_HZ: f64 = 440.0;

#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct DrawItemStruct {
    control_type: u32,
    control_id: u32,
    item_id: u32,
    item_action: u32,
    item_state: u32,
    window: Hwnd,
    dc: Hdc,
    rect: Rect,
    item_data: usize,
}

#[repr(C)]
struct Message {
    hwnd: Hwnd,
    message: u32,
    w_param: Wparam,
    l_param: Lparam,
    time: u32,
    point: Point,
}

type WindowProc = Option<unsafe extern "system" fn(Hwnd, u32, Wparam, Lparam) -> Lresult>;

#[repr(C)]
struct WindowClassW {
    style: u32,
    window_proc: WindowProc,
    class_extra: i32,
    window_extra: i32,
    instance: Hinstance,
    icon: Hicon,
    cursor: Hcursor,
    background: Hbrush,
    menu_name: *const u16,
    class_name: *const u16,
}

#[repr(C)]
struct OpenFileNameW {
    struct_size: u32,
    owner: Hwnd,
    instance: Hinstance,
    filter: *const u16,
    custom_filter: *mut u16,
    max_custom_filter: u32,
    filter_index: u32,
    file: *mut u16,
    max_file: u32,
    file_title: *mut u16,
    max_file_title: u32,
    initial_dir: *const u16,
    title: *const u16,
    flags: u32,
    file_offset: u16,
    file_extension: u16,
    default_extension: *const u16,
    custom_data: isize,
    hook: Option<unsafe extern "system" fn(Hwnd, u32, Wparam, Lparam) -> u32>,
    template_name: *const u16,
    reserved: *mut c_void,
    reserved_value: u32,
    flags_ex: u32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassW(class: *const WindowClassW) -> u16;
    fn CreateWindowExW(
        extended_style: u32,
        class_name: *const u16,
        window_name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: Hwnd,
        menu: Hmenu,
        instance: Hinstance,
        parameter: *mut c_void,
    ) -> Hwnd;
    fn DefWindowProcW(window: Hwnd, message: u32, w_param: Wparam, l_param: Lparam) -> Lresult;
    fn GetMessageW(message: *mut Message, window: Hwnd, min: u32, max: u32) -> i32;
    fn TranslateMessage(message: *const Message) -> i32;
    fn DispatchMessageW(message: *const Message) -> Lresult;
    fn PostQuitMessage(exit_code: i32);
    fn GetModuleHandleW(module_name: *const u16) -> Hinstance;
    fn LoadCursorW(instance: Hinstance, cursor_name: *const u16) -> Hcursor;
    fn ShowWindow(window: Hwnd, command: i32) -> i32;
    fn UpdateWindow(window: Hwnd) -> i32;
    fn SetWindowLongPtrW(window: Hwnd, index: i32, value: isize) -> isize;
    fn GetWindowLongPtrW(window: Hwnd, index: i32) -> isize;
    fn EnableWindow(window: Hwnd, enable: i32) -> i32;
    fn SetWindowTextW(window: Hwnd, text: *const u16) -> i32;
    fn PostMessageW(window: Hwnd, message: u32, w_param: Wparam, l_param: Lparam) -> i32;
    fn MessageBoxW(window: Hwnd, text: *const u16, title: *const u16, kind: u32) -> i32;
    fn GetLastError() -> u32;
    fn InvalidateRect(window: Hwnd, rect: *const Rect, erase: i32) -> i32;
    fn DrawTextW(dc: Hdc, text: *const u16, count: i32, rect: *mut Rect, format: u32) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn FillRect(dc: Hdc, rect: *const Rect, brush: Hbrush) -> i32;
    fn CreateSolidBrush(color: u32) -> Hbrush;
    fn CreatePen(style: i32, width: i32, color: u32) -> *mut c_void;
    fn SelectObject(dc: Hdc, object: *mut c_void) -> *mut c_void;
    fn DeleteObject(object: *mut c_void) -> i32;
    fn SetTextColor(dc: Hdc, color: u32) -> u32;
    fn SetBkMode(dc: Hdc, mode: i32) -> i32;
    fn MoveToEx(dc: Hdc, x: i32, y: i32, previous: *mut Point) -> i32;
    fn LineTo(dc: Hdc, x: i32, y: i32) -> i32;
}

#[link(name = "comdlg32")]
unsafe extern "system" {
    fn GetOpenFileNameW(file_name: *mut OpenFileNameW) -> i32;
    fn GetSaveFileNameW(file_name: *mut OpenFileNameW) -> i32;
    fn CommDlgExtendedError() -> u32;
}

#[link(name = "winmm")]
unsafe extern "system" {
    fn waveOutGetNumDevs() -> u32;
    fn PlaySoundW(sound: *const u16, module: Hinstance, flags: u32) -> i32;
}

const SND_SYNC: u32 = 0x0000;
const SND_NODEFAULT: u32 = 0x0002;
const SND_MEMORY: u32 = 0x0004;

#[derive(Default)]
struct AppState {
    session: HostSession,
    play_button: Hwnd,
    timeline_view: Hwnd,
    project_path_label: Hwnd,
    status_label: Hwnd,
    playback_result: Arc<Mutex<Option<Result<(), String>>>>,
    playback_running: bool,
}

pub fn run() -> Result<(), String> {
    let result = unsafe { run_message_loop() };
    if let Err(message) = &result {
        show_startup_error(message);
    }
    result
}

unsafe fn run_message_loop() -> Result<(), String> {
    let instance = GetModuleHandleW(null());
    if instance.is_null() {
        return Err(format!(
            "无法获取应用程序实例（Windows 错误 {}）",
            GetLastError()
        ));
    }

    let class_name = wide(CLASS_NAME);
    let cursor = LoadCursorW(null_mut(), IDC_ARROW as *const u16);
    let window_class = WindowClassW {
        style: CS_HREDRAW | CS_VREDRAW,
        window_proc: Some(window_proc),
        class_extra: 0,
        window_extra: 0,
        instance,
        icon: null_mut(),
        cursor,
        background: (COLOR_WINDOW + 1) as Hbrush,
        menu_name: null(),
        class_name: class_name.as_ptr(),
    };
    if RegisterClassW(&window_class) == 0 {
        return Err(format!(
            "无法注册主窗口类（Windows 错误 {}）",
            GetLastError()
        ));
    }

    let title = wide(WINDOW_TITLE);
    let window = CreateWindowExW(
        0,
        class_name.as_ptr(),
        title.as_ptr(),
        WS_OVERLAPPEDWINDOW | WS_VISIBLE,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        1040,
        720,
        null_mut(),
        null_mut(),
        instance,
        null_mut(),
    );
    if window.is_null() {
        return Err(format!("无法创建主窗口（Windows 错误 {}）", GetLastError()));
    }

    let mut state = AppState::default();
    let _instruction = create_child(
        window,
        instance,
        "STATIC",
        "Sky Wave 工程：可新建或打开工程，查看轨道片段，并导出 WAV。",
        WS_CHILD | WS_VISIBLE,
        28,
        28,
        920,
        28,
        0,
    )?;
    let _new_button = create_child(
        window,
        instance,
        "BUTTON",
        "新建工程",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP,
        28,
        72,
        110,
        40,
        NEW_ID,
    )?;
    let _open_button = create_child(
        window,
        instance,
        "BUTTON",
        "打开工程",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP,
        148,
        72,
        110,
        40,
        OPEN_ID,
    )?;
    let _save_button = create_child(
        window,
        instance,
        "BUTTON",
        "保存工程",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP,
        268,
        72,
        110,
        40,
        SAVE_ID,
    )?;
    let _export_button = create_child(
        window,
        instance,
        "BUTTON",
        "导出 WAV",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP,
        388,
        72,
        130,
        40,
        EXPORT_ID,
    )?;
    state.play_button = create_child(
        window,
        instance,
        "BUTTON",
        "播放 1 秒示例音",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP,
        528,
        72,
        190,
        40,
        PLAY_ID,
    )?;
    state.project_path_label = create_child(
        window,
        instance,
        "STATIC",
        "当前工程：未打开",
        WS_CHILD | WS_VISIBLE,
        28,
        132,
        950,
        30,
        0,
    )?;
    let _timeline_heading = create_child(
        window,
        instance,
        "STATIC",
        "轨道时间线（以秒显示片段位置与长度）",
        WS_CHILD | WS_VISIBLE,
        28,
        174,
        950,
        28,
        0,
    )?;
    state.timeline_view = create_child(
        window,
        instance,
        "STATIC",
        "",
        WS_CHILD | WS_VISIBLE | WS_BORDER | SS_OWNERDRAW,
        28,
        206,
        950,
        400,
        TIMELINE_ID,
    )?;
    state.status_label = create_child(
        window,
        instance,
        "STATIC",
        "状态：尚未打开工程。",
        WS_CHILD | WS_VISIBLE,
        28,
        624,
        950,
        34,
        0,
    )?;

    SetWindowLongPtrW(window, GWLP_USERDATA, &mut state as *mut AppState as isize);
    refresh_project_view(&mut state);
    ShowWindow(window, SW_SHOW);
    UpdateWindow(window);

    let mut message: Message = mem::zeroed();
    loop {
        let status = GetMessageW(&mut message, null_mut(), 0, 0);
        if status == -1 {
            return Err(format!(
                "Windows 消息循环失败（Windows 错误 {}）",
                GetLastError()
            ));
        }
        if status == 0 {
            return Ok(());
        }
        TranslateMessage(&message);
        DispatchMessageW(&message);
    }
}

unsafe fn create_child(
    parent: Hwnd,
    instance: Hinstance,
    class_name: &str,
    text: &str,
    style: u32,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    id: usize,
) -> Result<Hwnd, String> {
    let class_name = wide(class_name);
    let text = wide(text);
    let window = CreateWindowExW(
        0,
        class_name.as_ptr(),
        text.as_ptr(),
        style,
        x,
        y,
        width,
        height,
        parent,
        id as Hmenu,
        instance,
        null_mut(),
    );
    if window.is_null() {
        Err(format!(
            "无法创建窗口控件（Windows 错误 {}）",
            GetLastError()
        ))
    } else {
        Ok(window)
    }
}

unsafe fn handle_command(window: Hwnd, state: &mut AppState, command_id: usize) {
    match command_id {
        NEW_ID => match choose_file(window, true, "新建 Maustudio 工程", "sky", "Maustudio 工程")
        {
            Ok(Some(path)) => match state.session.new_project(&path) {
                Ok(()) => {
                    refresh_project_view(state);
                    set_status(
                        state.status_label,
                        &format!("工程已创建并保存：{}", path.display()),
                    );
                }
                Err(message) => set_status(state.status_label, &message),
            },
            Ok(None) => {}
            Err(message) => set_status(state.status_label, &message),
        },
        OPEN_ID => match choose_file(
            window,
            false,
            "打开 Maustudio 工程",
            "sky",
            "Maustudio 工程",
        ) {
            Ok(Some(path)) => match state.session.open_project(&path) {
                Ok(()) => {
                    refresh_project_view(state);
                    set_status(
                        state.status_label,
                        &format!("工程已打开：{}", path.display()),
                    );
                }
                Err(message) => set_status(state.status_label, &message),
            },
            Ok(None) => {}
            Err(message) => set_status(state.status_label, &message),
        },
        SAVE_ID => match state.session.save_project() {
            Ok(()) => set_status(state.status_label, "工程已保存。"),
            Err(message) => set_status(state.status_label, &message),
        },
        EXPORT_ID => match choose_file(window, true, "导出 WAV 文件", "wav", "WAV 音频") {
            Ok(Some(path)) => match state.session.export_wav(&path) {
                Ok(()) => set_status(
                    state.status_label,
                    &format!("WAV 已导出：{}", path.display()),
                ),
                Err(message) => set_status(state.status_label, &message),
            },
            Ok(None) => {}
            Err(message) => set_status(state.status_label, &message),
        },
        PLAY_ID => start_playback(window, state),
        _ => {}
    }
}

unsafe fn choose_file(
    owner: Hwnd,
    save: bool,
    title: &str,
    extension: &str,
    file_type: &str,
) -> Result<Option<PathBuf>, String> {
    let filter = double_nul_terminated(&[
        &format!("{file_type} (*.{extension})"),
        &format!("*.{extension}"),
        "所有文件 (*.*)",
        "*.*",
    ]);
    let title = wide(title);
    let default_extension = wide(extension);
    let mut file = vec![0u16; 32_768];
    let mut dialog: OpenFileNameW = mem::zeroed();
    dialog.struct_size = mem::size_of::<OpenFileNameW>() as u32;
    dialog.owner = owner;
    dialog.filter = filter.as_ptr();
    dialog.filter_index = 1;
    dialog.file = file.as_mut_ptr();
    dialog.max_file = file.len() as u32;
    dialog.title = title.as_ptr();
    dialog.default_extension = default_extension.as_ptr();
    dialog.flags = OFN_EXPLORER | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
    if save {
        dialog.flags |= OFN_HIDEREADONLY;
    } else {
        dialog.flags |= OFN_FILEMUSTEXIST;
    }

    let accepted = if save {
        GetSaveFileNameW(&mut dialog)
    } else {
        GetOpenFileNameW(&mut dialog)
    };
    if accepted == 0 {
        let error = CommDlgExtendedError();
        return if error == 0 {
            Ok(None)
        } else {
            Err(format!("文件选择窗口失败（Windows 错误 0x{error:08X}）"))
        };
    }

    let length = file
        .iter()
        .position(|unit| *unit == 0)
        .ok_or_else(|| "Windows 返回的文件路径无效。".to_string())?;
    Ok(Some(PathBuf::from(std::ffi::OsString::from_wide(
        &file[..length],
    ))))
}

fn double_nul_terminated(parts: &[&str]) -> Vec<u16> {
    let mut result = Vec::new();
    for part in parts {
        result.extend(part.encode_utf16());
        result.push(0);
    }
    result.push(0);
    result
}

unsafe fn refresh_project_view(state: &mut AppState) {
    let path = state
        .session
        .project_path()
        .map(|path| format!("当前工程：{}", path.display()))
        .unwrap_or_else(|| "当前工程：未打开".to_string());
    SetWindowTextW(state.project_path_label, wide(&path).as_ptr());
    InvalidateRect(state.timeline_view, null(), 1);
}

unsafe fn draw_timeline(project: Option<&project_core::Project>, item: &mut DrawItemStruct) {
    let dc = item.dc;
    let bounds = item.rect;
    let white = (COLOR_WINDOW + 1) as Hbrush;
    FillRect(dc, &bounds, white);
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, color_ref(44, 52, 64));

    let Some(project) = project else {
        draw_text(
            dc,
            "打开或新建工程后，轨道片段会显示在这里。",
            Rect {
                left: 20,
                top: 18,
                right: bounds.right - 20,
                bottom: 52,
            },
        );
        return;
    };

    let label_width = 150;
    let header_height = 34;
    let row_height = 48;
    let plot_width = (bounds.right - bounds.left - label_width - 18).max(1);
    let end_frame = project
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .map(|clip| clip.timeline_start_frame.saturating_add(clip.frame_length))
        .max()
        .unwrap_or(0);
    let total_seconds = end_frame as f64 / project.sample_rate as f64;
    let visible_seconds = total_seconds.ceil().max(5.0);
    let pixels_per_second = plot_width as f64 / visible_seconds;
    let grid_pen = CreatePen(0, 1, color_ref(225, 230, 236));
    let old_pen = SelectObject(dc, grid_pen);

    draw_text(
        dc,
        "轨道",
        Rect {
            left: 12,
            top: 6,
            right: label_width - 12,
            bottom: header_height,
        },
    );
    let tick_step_seconds = (visible_seconds / 10.0).ceil().max(1.0) as usize;
    let tick_count = (visible_seconds / tick_step_seconds as f64).ceil() as usize;
    for tick in 0..=tick_count {
        let second = tick * tick_step_seconds;
        let x = label_width + (second as f64 * pixels_per_second) as i32;
        if x >= bounds.right - 8 {
            break;
        }
        MoveToEx(dc, x, header_height, null_mut());
        LineTo(dc, x, bounds.bottom - 4);
        draw_text(
            dc,
            &format!("{second}s"),
            Rect {
                left: x + 4,
                top: 4,
                right: (x + 52).min(bounds.right - 4),
                bottom: header_height,
            },
        );
    }

    let clip_brush = CreateSolidBrush(color_ref(69, 139, 222));
    for (track_index, track) in project.tracks.iter().enumerate() {
        let row_top = header_height + track_index as i32 * row_height;
        if row_top + row_height > bounds.bottom {
            break;
        }
        MoveToEx(dc, 8, row_top + row_height, null_mut());
        LineTo(dc, bounds.right - 8, row_top + row_height);
        draw_text(
            dc,
            &track.id,
            Rect {
                left: 12,
                top: row_top + 6,
                right: label_width - 12,
                bottom: row_top + row_height - 6,
            },
        );

        for clip in &track.clips {
            let start_seconds = clip.timeline_start_frame as f64 / project.sample_rate as f64;
            let end_seconds = start_seconds + clip.frame_length as f64 / project.sample_rate as f64;
            if start_seconds >= visible_seconds || end_seconds <= 0.0 {
                continue;
            }
            let left = label_width + (start_seconds.max(0.0) * pixels_per_second) as i32;
            let right = label_width + (end_seconds.min(visible_seconds) * pixels_per_second) as i32;
            if right - left < 3 {
                continue;
            }
            let mut clip_rect = Rect {
                left: left + 1,
                top: row_top + 9,
                right: right - 1,
                bottom: row_top + row_height - 8,
            };
            FillRect(dc, &clip_rect, clip_brush);
            SetTextColor(dc, color_ref(255, 255, 255));
            clip_rect.left += 6;
            draw_text(dc, &clip.id, clip_rect);
            SetTextColor(dc, color_ref(44, 52, 64));
        }
    }

    SelectObject(dc, old_pen);
    DeleteObject(grid_pen);
    DeleteObject(clip_brush);
}

unsafe fn draw_text(dc: Hdc, text: &str, mut bounds: Rect) {
    let text = wide(text);
    DrawTextW(
        dc,
        text.as_ptr(),
        -1,
        &mut bounds,
        DT_SINGLELINE | DT_VCENTER,
    );
}

fn color_ref(red: u8, green: u8, blue: u8) -> u32 {
    u32::from(red) | (u32::from(green) << 8) | (u32::from(blue) << 16)
}

unsafe extern "system" fn window_proc(
    window: Hwnd,
    message: u32,
    w_param: Wparam,
    l_param: Lparam,
) -> Lresult {
    match message {
        WM_DRAWITEM if (w_param & 0xffff) == TIMELINE_ID => {
            let state_ptr = GetWindowLongPtrW(window, GWLP_USERDATA) as *mut AppState;
            if !state_ptr.is_null() {
                let draw_item = l_param as *mut DrawItemStruct;
                if !draw_item.is_null() {
                    draw_timeline((*state_ptr).session.project(), &mut *draw_item);
                }
            }
            1
        }
        WM_COMMAND if (w_param >> 16) == BN_CLICKED => {
            let state_ptr = GetWindowLongPtrW(window, GWLP_USERDATA) as *mut AppState;
            if !state_ptr.is_null() {
                handle_command(window, &mut *state_ptr, w_param & 0xffff);
            }
            0
        }
        WM_AUDIO_DONE => {
            let state_ptr = GetWindowLongPtrW(window, GWLP_USERDATA) as *mut AppState;
            if !state_ptr.is_null() {
                finish_playback(&mut *state_ptr);
            }
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(window, message, w_param, l_param),
    }
}

unsafe fn start_playback(window: Hwnd, state: &mut AppState) {
    if state.playback_running {
        return;
    }
    state.playback_running = true;
    SetWindowTextW(
        state.status_label,
        wide("正在尝试通过 Windows 默认输出设备播放……").as_ptr(),
    );
    EnableWindow(state.play_button, 0);

    let result_slot = Arc::clone(&state.playback_result);
    let window_handle = window as isize;
    let worker = thread::Builder::new()
        .name("maustudio-example-audio".to_string())
        .spawn(move || {
            let result = play_one_second_example();
            if let Ok(mut slot) = result_slot.lock() {
                *slot = Some(result);
            }
            PostMessageW(window_handle as Hwnd, WM_AUDIO_DONE, 0, 0);
        });

    if let Err(error) = worker {
        state.playback_running = false;
        EnableWindow(state.play_button, 1);
        set_status(
            state.status_label,
            &format!("无法启动音频工作线程：{error}"),
        );
    }
}

unsafe fn finish_playback(state: &mut AppState) {
    state.playback_running = false;
    EnableWindow(state.play_button, 1);
    let result = state
        .playback_result
        .lock()
        .ok()
        .and_then(|mut slot| slot.take())
        .unwrap_or_else(|| Err("音频工作线程未能返回播放结果。".to_string()));
    match result {
        Ok(()) => set_status(state.status_label, "示例音播放完成：440 Hz，1 秒。"),
        Err(message) => set_status(state.status_label, &message),
    }
}

unsafe fn set_status(label: Hwnd, message: &str) {
    SetWindowTextW(label, wide(message).as_ptr());
}

fn play_one_second_example() -> Result<(), String> {
    let device_count = unsafe { waveOutGetNumDevs() };
    if device_count == 0 {
        return Err(output_device_error(false).to_string());
    }

    let wave = one_second_example_wav();
    let played = unsafe {
        PlaySoundW(
            wave.as_ptr() as *const u16,
            null_mut(),
            SND_MEMORY | SND_SYNC | SND_NODEFAULT,
        )
    };
    if played == 0 {
        return Err(output_device_error(true).to_string());
    }
    Ok(())
}

fn output_device_error(device_was_detected: bool) -> &'static str {
    if device_was_detected {
        "Windows 检测到音频设备，但无法通过默认输出设备播放示例音。请检查设备连接、默认输出设备与驱动。"
    } else {
        "未检测到 Windows 音频输出设备。请连接或启用扬声器/耳机，并在 Windows 声音设置中选择默认输出设备。"
    }
}

fn one_second_example_wav() -> Vec<u8> {
    let data_bytes = SAMPLE_FRAMES * 2;
    let mut wave = Vec::with_capacity(44 + data_bytes);
    wave.extend_from_slice(b"RIFF");
    wave.extend_from_slice(&(36u32 + data_bytes as u32).to_le_bytes());
    wave.extend_from_slice(b"WAVEfmt ");
    wave.extend_from_slice(&16u32.to_le_bytes());
    wave.extend_from_slice(&1u16.to_le_bytes());
    wave.extend_from_slice(&1u16.to_le_bytes());
    wave.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    wave.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    wave.extend_from_slice(&2u16.to_le_bytes());
    wave.extend_from_slice(&16u16.to_le_bytes());
    wave.extend_from_slice(b"data");
    wave.extend_from_slice(&(data_bytes as u32).to_le_bytes());

    for frame in 0..SAMPLE_FRAMES {
        let phase = std::f64::consts::TAU * TONE_HZ * frame as f64 / SAMPLE_RATE as f64;
        let sample = (phase.sin() * i16::MAX as f64 * 0.2).round() as i16;
        wave.extend_from_slice(&sample.to_le_bytes());
    }
    wave
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn show_startup_error(message: &str) {
    let text = wide(message);
    let title = wide("Maustudio 启动失败");
    unsafe {
        MessageBoxW(null_mut(), text.as_ptr(), title.as_ptr(), 0x0000_0010);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        double_nul_terminated, one_second_example_wav, output_device_error, DrawItemStruct,
        OpenFileNameW, SAMPLE_FRAMES, SAMPLE_RATE,
    };

    #[test]
    fn raw_win32_dialog_and_draw_item_layouts_match_windows_x64() {
        assert_eq!(std::mem::size_of::<OpenFileNameW>(), 152);
        assert_eq!(std::mem::size_of::<DrawItemStruct>(), 64);
    }

    #[test]
    fn file_filter_has_the_required_double_null_terminator() {
        let filter = double_nul_terminated(&["工程", "*.sky"]);

        assert_eq!(&filter[filter.len() - 2..], &[0, 0]);
    }

    #[test]
    fn example_sound_is_one_second_of_mono_pcm_at_48khz() {
        let wave = one_second_example_wav();

        assert_eq!(wave.len(), 44 + SAMPLE_FRAMES * 2);
        assert_eq!(&wave[0..4], b"RIFF");
        assert_eq!(&wave[8..12], b"WAVE");
        assert_eq!(u16::from_le_bytes(wave[20..22].try_into().unwrap()), 1);
        assert_eq!(u16::from_le_bytes(wave[22..24].try_into().unwrap()), 1);
        assert_eq!(
            u32::from_le_bytes(wave[24..28].try_into().unwrap()),
            SAMPLE_RATE
        );
        assert_eq!(u16::from_le_bytes(wave[34..36].try_into().unwrap()), 16);
        assert_eq!(u32::from_le_bytes(wave[40..44].try_into().unwrap()), 96_000);
        assert!(i16::from_le_bytes(wave[46..48].try_into().unwrap()) > 0);
    }

    #[test]
    fn missing_output_device_has_a_clear_user_message() {
        let message = output_device_error(false);

        assert!(message.contains("未检测到 Windows 音频输出设备"));
        assert!(message.contains("默认输出设备"));
    }
}
