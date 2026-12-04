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
use audio_core::{ChannelMap, MixerGraph, NodeRef};
use midi_core::{Phrase, Tick};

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
const VIEW_TIMELINE_ID: usize = 1006;
const VIEW_PIANO_ID: usize = 1007;
const VIEW_MIXER_ID: usize = 1008;
const VIEW_PLUGIN_ID: usize = 1009;
const ADD_PIANO_NOTE_ID: usize = 1010;
const MIXER_GAIN_DOWN_ID: usize = 1011;
const MIXER_GAIN_UP_ID: usize = 1012;
const MIXER_MUTE_ID: usize = 1013;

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
const SW_HIDE: i32 = 0;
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
const MIDI_PPQN: u64 = 480;
const MIDI_PREVIEW_TICKS: u64 = MIDI_PPQN * 4 * 4;
const MIDI_PREVIEW_STEPS: u64 = MIDI_PREVIEW_TICKS / (MIDI_PPQN / 4);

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
    view: ViewMode,
    play_button: Hwnd,
    timeline_view: Hwnd,
    view_heading: Hwnd,
    project_path_label: Hwnd,
    status_label: Hwnd,
    piano_add_button: Hwnd,
    mixer_gain_down_button: Hwnd,
    mixer_gain_up_button: Hwnd,
    mixer_mute_button: Hwnd,
    piano_phrase: Phrase,
    next_piano_tick: u64,
    next_piano_pitch: u8,
    mixer_graph: Option<MixerGraph>,
    mixer_channels: Vec<(NodeRef, String)>,
    mixer_master: Option<NodeRef>,
    playback_result: Arc<Mutex<Option<Result<(), String>>>>,
    playback_running: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum ViewMode {
    #[default]
    Timeline,
    PianoRoll,
    Mixer,
    Plugins,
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
    let _timeline_tab = create_child(
        window,
        instance,
        "BUTTON",
        "时间线",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP,
        730,
        72,
        70,
        40,
        VIEW_TIMELINE_ID,
    )?;
    let _piano_tab = create_child(
        window,
        instance,
        "BUTTON",
        "钢琴卷帘",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP,
        806,
        72,
        80,
        40,
        VIEW_PIANO_ID,
    )?;
    let _mixer_tab = create_child(
        window,
        instance,
        "BUTTON",
        "调音台",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP,
        892,
        72,
        70,
        40,
        VIEW_MIXER_ID,
    )?;
    let _plugins_tab = create_child(
        window,
        instance,
        "BUTTON",
        "插件",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP,
        968,
        72,
        60,
        40,
        VIEW_PLUGIN_ID,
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
    state.piano_add_button = create_child(
        window,
        instance,
        "BUTTON",
        "添加 MIDI 音符",
        WS_CHILD | WS_TABSTOP,
        28,
        174,
        140,
        40,
        ADD_PIANO_NOTE_ID,
    )?;
    state.mixer_gain_down_button = create_child(
        window,
        instance,
        "BUTTON",
        "主控 -1 dB",
        WS_CHILD | WS_TABSTOP,
        28,
        174,
        112,
        40,
        MIXER_GAIN_DOWN_ID,
    )?;
    state.mixer_gain_up_button = create_child(
        window,
        instance,
        "BUTTON",
        "主控 +1 dB",
        WS_CHILD | WS_TABSTOP,
        148,
        174,
        112,
        40,
        MIXER_GAIN_UP_ID,
    )?;
    state.mixer_mute_button = create_child(
        window,
        instance,
        "BUTTON",
        "切换主控静音",
        WS_CHILD | WS_TABSTOP,
        268,
        174,
        140,
        40,
        MIXER_MUTE_ID,
    )?;
    state.view_heading = create_child(
        window,
        instance,
        "STATIC",
        "轨道时间线",
        WS_CHILD | WS_VISIBLE,
        28,
        224,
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
        256,
        950,
        350,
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
        VIEW_TIMELINE_ID => select_view(state, ViewMode::Timeline),
        VIEW_PIANO_ID => select_view(state, ViewMode::PianoRoll),
        VIEW_MIXER_ID => select_view(state, ViewMode::Mixer),
        VIEW_PLUGIN_ID => select_view(state, ViewMode::Plugins),
        ADD_PIANO_NOTE_ID => add_piano_preview_note(state),
        MIXER_GAIN_DOWN_ID => adjust_master_gain(state, -1.0),
        MIXER_GAIN_UP_ID => adjust_master_gain(state, 1.0),
        MIXER_MUTE_ID => toggle_master_mute(state),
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

unsafe fn select_view(state: &mut AppState, view: ViewMode) {
    state.view = view;
    let (heading, status) = match view {
        ViewMode::Timeline => ("轨道时间线", "时间线显示当前工程的轨道和音频片段。"),
        ViewMode::PianoRoll => (
            "钢琴卷帘（MIDI 预览）",
            "钢琴卷帘中的 MIDI 音符仅保存在内存；当前工程格式尚未保存 MIDI 音符。",
        ),
        ViewMode::Mixer => (
            "调音台（混音图预览）",
            "主控调整连接到 audio-core 混音图，但尚未作用于播放、WAV 导出或工程保存。",
        ),
        ViewMode::Plugins => (
            "插件状态",
            "这里只查看工程保存的插件快照；VST3 扫描、实例化、界面和音频处理尚未实现。",
        ),
    };
    SetWindowTextW(state.view_heading, wide(heading).as_ptr());
    set_status(state.status_label, status);
    ShowWindow(
        state.piano_add_button,
        if view == ViewMode::PianoRoll {
            SW_SHOW
        } else {
            SW_HIDE
        },
    );
    for button in [
        state.mixer_gain_down_button,
        state.mixer_gain_up_button,
        state.mixer_mute_button,
    ] {
        ShowWindow(
            button,
            if view == ViewMode::Mixer {
                SW_SHOW
            } else {
                SW_HIDE
            },
        );
    }
    InvalidateRect(state.timeline_view, null(), 1);
}

unsafe fn add_piano_preview_note(state: &mut AppState) {
    if state.next_piano_tick >= MIDI_PREVIEW_TICKS {
        set_status(
            state.status_label,
            "四小节 MIDI 预览已放满；这些音符还没有写入工程文件。",
        );
        return;
    }
    let pitch = state.next_piano_pitch;
    match state.piano_phrase.insert_note(
        Tick(state.next_piano_tick),
        Tick(MIDI_PPQN / 4),
        pitch,
        100,
        0,
    ) {
        Ok(_) => {
            state.next_piano_tick += MIDI_PPQN / 4;
            state.next_piano_pitch = if pitch >= 83 { 60 } else { pitch + 1 };
            let note_count = state.piano_phrase.notes().len();
            set_status(
                state.status_label,
                &format!("已加入预览音符（MIDI {pitch}）；当前共 {note_count} 个，尚未写入工程。"),
            );
            InvalidateRect(state.timeline_view, null(), 1);
        }
        Err(error) => set_status(
            state.status_label,
            &format!("无法添加 MIDI 预览音符：{error}"),
        ),
    }
}

unsafe fn adjust_master_gain(state: &mut AppState, delta_db: f32) {
    let (Some(graph), Some(master)) = (state.mixer_graph.as_mut(), state.mixer_master) else {
        set_status(state.status_label, "请先打开或新建工程，再调整混音图。");
        return;
    };
    let current = match graph.node(master) {
        Ok(node) => node.strip().gain_db(),
        Err(error) => {
            set_status(state.status_label, &format!("无法读取主控增益：{error}"));
            return;
        }
    };
    let next = (current + delta_db).clamp(-60.0, 12.0);
    match graph.set_gain_db(master, next) {
        Ok(()) => {
            set_status(
                state.status_label,
                &format!("主控增益：{next:.1} dB（仅内存混音图，尚未接入播放或导出）。"),
            );
            InvalidateRect(state.timeline_view, null(), 1);
        }
        Err(error) => set_status(state.status_label, &format!("无法调整主控增益：{error}")),
    }
}

unsafe fn toggle_master_mute(state: &mut AppState) {
    let (Some(graph), Some(master)) = (state.mixer_graph.as_mut(), state.mixer_master) else {
        set_status(state.status_label, "请先打开或新建工程，再调整混音图。");
        return;
    };
    let muted = match graph.node(master) {
        Ok(node) => node.strip().mute(),
        Err(error) => {
            set_status(
                state.status_label,
                &format!("无法读取主控静音状态：{error}"),
            );
            return;
        }
    };
    match graph.set_mute(master, !muted) {
        Ok(()) => {
            set_status(
                state.status_label,
                if muted {
                    "主控已取消静音（仅内存混音图，尚未接入播放或导出）。"
                } else {
                    "主控已静音（仅内存混音图，尚未接入播放或导出）。"
                },
            );
            InvalidateRect(state.timeline_view, null(), 1);
        }
        Err(error) => set_status(state.status_label, &format!("无法切换主控静音：{error}")),
    }
}

fn build_mixer_graph(
    project: &project_core::Project,
) -> Result<(MixerGraph, Vec<(NodeRef, String)>, NodeRef), String> {
    let mut graph = MixerGraph::new(project.sample_rate, 2)
        .map_err(|error| format!("无法创建混音图：{error}"))?;
    let master = NodeRef::Master(graph.master());
    let mut channels = vec![(master, "主控".to_string())];
    for track in &project.tracks {
        let id = graph
            .add_track(track.id.clone(), 1)
            .map_err(|error| format!("无法为轨道“{}”创建混音条：{error}", track.id))?;
        graph
            .connect(id, graph.master(), ChannelMap::mono_to_stereo())
            .map_err(|error| format!("无法连接轨道“{}”到主控：{error}", track.id))?;
        channels.push((NodeRef::Track(id), track.id.clone()));
    }
    Ok((graph, channels, master))
}

unsafe fn rebuild_mixer_graph(state: &mut AppState) {
    state.mixer_graph = None;
    state.mixer_channels.clear();
    state.mixer_master = None;
    let Some(project) = state.session.project() else {
        return;
    };
    match build_mixer_graph(project) {
        Ok((graph, channels, master)) => {
            state.mixer_graph = Some(graph);
            state.mixer_channels = channels;
            state.mixer_master = Some(master);
        }
        Err(message) => set_status(state.status_label, &message),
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
    state.piano_phrase = Phrase::default();
    state.next_piano_tick = 0;
    state.next_piano_pitch = 60;
    rebuild_mixer_graph(state);
    select_view(state, state.view);
    InvalidateRect(state.timeline_view, null(), 1);
}

unsafe fn draw_active_view(state: &AppState, item: &mut DrawItemStruct) {
    match state.view {
        ViewMode::Timeline => draw_timeline(state.session.project(), item),
        ViewMode::PianoRoll => draw_piano_roll(&state.piano_phrase, item),
        ViewMode::Mixer => draw_mixer(state.mixer_graph.as_ref(), &state.mixer_channels, item),
        ViewMode::Plugins => draw_plugins(state.session.project(), item),
    }
}

unsafe fn draw_piano_roll(phrase: &Phrase, item: &mut DrawItemStruct) {
    let dc = item.dc;
    let bounds = item.rect;
    FillRect(dc, &bounds, (COLOR_WINDOW + 1) as Hbrush);
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, color_ref(44, 52, 64));

    let key_width = 76;
    let header_height = 28;
    let pitch_rows = 36i32;
    let key_height = 8i32;
    let plot_left = key_width;
    let plot_width = (bounds.right - plot_left - 8).max(1);
    let step_ticks = MIDI_PPQN / 4;
    let step_width = plot_width as f64 / MIDI_PREVIEW_STEPS as f64;
    let white_brush = CreateSolidBrush(color_ref(250, 251, 253));
    let black_brush = CreateSolidBrush(color_ref(237, 240, 244));
    let note_brush = CreateSolidBrush(color_ref(69, 139, 222));
    let minor_pen = CreatePen(0, 1, color_ref(228, 232, 238));
    let major_pen = CreatePen(0, 1, color_ref(185, 194, 207));
    let old_pen = SelectObject(dc, minor_pen);
    let black_pitch_classes = [1u8, 3, 6, 8, 10];

    for row in 0..pitch_rows {
        let pitch = 83 - row as u8;
        let top = header_height + row * key_height;
        let row_rect = Rect {
            left: 0,
            top,
            right: bounds.right - 4,
            bottom: top + key_height,
        };
        let brush = if black_pitch_classes.contains(&(pitch % 12)) {
            black_brush
        } else {
            white_brush
        };
        FillRect(dc, &row_rect, brush);
        MoveToEx(dc, 0, top + key_height, null_mut());
        LineTo(dc, bounds.right - 4, top + key_height);
        if pitch % 12 == 0 {
            draw_text(
                dc,
                &midi_note_name(pitch),
                Rect {
                    left: 8,
                    top,
                    right: key_width - 8,
                    bottom: top + key_height + 2,
                },
            );
        }
    }

    for step in 0..=MIDI_PREVIEW_STEPS {
        let x = plot_left + (step as f64 * step_width) as i32;
        SelectObject(dc, if step % 16 == 0 { major_pen } else { minor_pen });
        MoveToEx(dc, x, header_height, null_mut());
        LineTo(dc, x, header_height + pitch_rows * key_height);
        if step % 16 == 0 && step < MIDI_PREVIEW_STEPS {
            draw_text(
                dc,
                &format!("{}", step / 16 + 1),
                Rect {
                    left: x + 4,
                    top: 2,
                    right: (x + 32).min(bounds.right - 4),
                    bottom: header_height - 2,
                },
            );
        }
    }

    SetTextColor(dc, color_ref(255, 255, 255));
    for note in phrase.notes() {
        if note.pitch < 48 || note.pitch > 83 || note.start.get() >= MIDI_PREVIEW_TICKS {
            continue;
        }
        let start =
            (note.start.get() as f64 / MIDI_PREVIEW_TICKS as f64 * plot_width as f64) as i32;
        let end_tick = note.start.get().saturating_add(note.duration.get());
        let end = (end_tick.min(MIDI_PREVIEW_TICKS) as f64 / MIDI_PREVIEW_TICKS as f64
            * plot_width as f64) as i32;
        let top = header_height + (83 - note.pitch) as i32 * key_height + 1;
        let note_rect = Rect {
            left: plot_left + start + 1,
            top,
            right: (plot_left + end - 1).max(plot_left + start + 5),
            bottom: top + key_height - 1,
        };
        FillRect(dc, &note_rect, note_brush);
    }

    SelectObject(dc, old_pen);
    DeleteObject(minor_pen);
    DeleteObject(major_pen);
    DeleteObject(white_brush);
    DeleteObject(black_brush);
    DeleteObject(note_brush);
    let _ = step_ticks;
}

unsafe fn draw_mixer(
    graph: Option<&MixerGraph>,
    channels: &[(NodeRef, String)],
    item: &mut DrawItemStruct,
) {
    let dc = item.dc;
    let bounds = item.rect;
    FillRect(dc, &bounds, (COLOR_WINDOW + 1) as Hbrush);
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, color_ref(44, 52, 64));
    let Some(graph) = graph else {
        draw_text(
            dc,
            "打开或新建工程后，这里会生成主控和轨道混音条。",
            Rect {
                left: 20,
                top: 18,
                right: bounds.right - 20,
                bottom: 48,
            },
        );
        return;
    };

    let name_width = 150;
    let bar_left = name_width + 18;
    let bar_width = (bounds.right - bar_left - 150).max(1);
    let row_height = 58;
    let bar_brush = CreateSolidBrush(color_ref(72, 164, 131));
    let background_brush = CreateSolidBrush(color_ref(234, 239, 243));
    for (index, (node_ref, name)) in channels.iter().enumerate() {
        let Ok(node) = graph.node(*node_ref) else {
            continue;
        };
        let strip = node.strip();
        let top = 14 + index as i32 * row_height;
        if top + row_height > bounds.bottom {
            break;
        }
        draw_text(
            dc,
            name,
            Rect {
                left: 12,
                top: top + 4,
                right: name_width,
                bottom: top + 30,
            },
        );
        let background = Rect {
            left: bar_left,
            top: top + 9,
            right: bar_left + bar_width,
            bottom: top + 27,
        };
        FillRect(dc, &background, background_brush);
        let normalized = ((strip.gain_db() + 60.0) / 72.0).clamp(0.0, 1.0);
        let fill_width = (normalized * bar_width as f32) as i32;
        if fill_width > 0 {
            let fill = Rect {
                right: bar_left + fill_width,
                ..background
            };
            FillRect(dc, &fill, bar_brush);
        }
        let state = if strip.mute() { "靜音" } else { "正常" };
        draw_text(
            dc,
            &format!("{:.1} dB  |  {state}", strip.gain_db()),
            Rect {
                left: bar_left,
                top: top + 30,
                right: bounds.right - 12,
                bottom: top + row_height - 4,
            },
        );
    }
    DeleteObject(bar_brush);
    DeleteObject(background_brush);
}

unsafe fn draw_plugins(project: Option<&project_core::Project>, item: &mut DrawItemStruct) {
    let dc = item.dc;
    let bounds = item.rect;
    FillRect(dc, &bounds, (COLOR_WINDOW + 1) as Hbrush);
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, color_ref(44, 52, 64));
    let Some(project) = project else {
        draw_text(
            dc,
            "打开或新建工程后，这里会显示工程中保存的插件快照。",
            Rect {
                left: 20,
                top: 18,
                right: bounds.right - 20,
                bottom: 48,
            },
        );
        return;
    };
    if project.plugins.is_empty() {
        draw_text(
            dc,
            "当前工程没有已保存的插件实例。",
            Rect {
                left: 20,
                top: 18,
                right: bounds.right - 20,
                bottom: 48,
            },
        );
        draw_text(
            dc,
            "VST3 扫描、实例化、编辑器窗口和音频处理尚未实现。",
            Rect {
                left: 20,
                top: 54,
                right: bounds.right - 20,
                bottom: 84,
            },
        );
        return;
    }

    let mut top = 12;
    for plugin in &project.plugins {
        let identity = plugin.descriptor().identity();
        draw_text(
            dc,
            &format!(
                "{} — {} {}",
                identity.name(),
                identity.vendor(),
                identity.version()
            ),
            Rect {
                left: 18,
                top,
                right: bounds.right - 16,
                bottom: top + 24,
            },
        );
        top += 24;
        draw_text(
            dc,
            &format!(
                "架构：{}    状态：{}    延迟：{} 帧",
                plugin.descriptor().architecture().as_str(),
                plugin.availability().as_tag(),
                plugin.descriptor().latency_frames()
            ),
            Rect {
                left: 30,
                top,
                right: bounds.right - 16,
                bottom: top + 22,
            },
        );
        top += 24;
        for parameter in plugin.state().parameters().iter().take(6) {
            draw_text(
                dc,
                &format!("{}：{:.3}", parameter.id(), parameter.value()),
                Rect {
                    left: 44,
                    top,
                    right: bounds.right - 16,
                    bottom: top + 20,
                },
            );
            top += 20;
        }
        top += 12;
        if top + 24 >= bounds.bottom {
            break;
        }
    }
}

fn midi_note_name(pitch: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    format!(
        "{}{}",
        NAMES[(pitch % 12) as usize],
        i16::from(pitch / 12) - 1
    )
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
                    draw_active_view(&*state_ptr, &mut *draw_item);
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
