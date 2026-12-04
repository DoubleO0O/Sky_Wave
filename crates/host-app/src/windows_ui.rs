//! Small Win32 shell for the first audible Windows smoke check.
//!
//! The one-second tone uses PlaySound only as a short bring-up probe. That
//! legacy waveform API is not the planned real-time engine; the production
//! audio path still needs a Windows-tested WASAPI implementation.

use std::{
    ffi::c_void,
    mem,
    ptr::{null, null_mut},
    sync::{Arc, Mutex},
    thread,
};

type Hwnd = *mut c_void;
type Hinstance = *mut c_void;
type Hcursor = *mut c_void;
type Hicon = *mut c_void;
type Hbrush = *mut c_void;
type Hmenu = *mut c_void;
type Lresult = isize;
type Wparam = usize;
type Lparam = isize;

const CLASS_NAME: &str = "MaustudioMinimalWindow";
const WINDOW_TITLE: &str = "Maustudio - Sky Wave";
const BUTTON_ID: usize = 1001;

const CS_VREDRAW: u32 = 0x0001;
const CS_HREDRAW: u32 = 0x0002;
const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_CHILD: u32 = 0x4000_0000;
const WS_TABSTOP: u32 = 0x0001_0000;
const WM_DESTROY: u32 = 0x0002;
const WM_COMMAND: u32 = 0x0111;
const WM_APP: u32 = 0x8000;
const WM_AUDIO_DONE: u32 = WM_APP + 1;
const BN_CLICKED: usize = 0;
const GWLP_USERDATA: i32 = -21;
const CW_USEDEFAULT: i32 = 0x8000_0000u32 as i32;
const SW_SHOW: i32 = 5;
const IDC_ARROW: usize = 32512;
const COLOR_WINDOW: usize = 5;

const SAMPLE_RATE: u32 = 48_000;
const SAMPLE_FRAMES: usize = SAMPLE_RATE as usize;
const TONE_HZ: f64 = 440.0;

#[repr(C)]
struct Point {
    x: i32,
    y: i32,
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
    play_button: Hwnd,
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
        820,
        420,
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
        "点击按钮，播放 1 秒、440 Hz 的示例音。",
        WS_CHILD | WS_VISIBLE,
        28,
        28,
        740,
        32,
        0,
    )?;
    state.play_button = create_child(
        window,
        instance,
        "BUTTON",
        "播放 1 秒示例音",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP,
        28,
        78,
        230,
        42,
        BUTTON_ID,
    )?;
    state.status_label = create_child(
        window,
        instance,
        "STATIC",
        "状态：尚未开始播放。若系统没有可用的输出设备，窗口会给出明确的设备错误。",
        WS_CHILD | WS_VISIBLE,
        28,
        144,
        740,
        58,
        0,
    )?;

    SetWindowLongPtrW(window, GWLP_USERDATA, &mut state as *mut AppState as isize);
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

unsafe extern "system" fn window_proc(
    window: Hwnd,
    message: u32,
    w_param: Wparam,
    l_param: Lparam,
) -> Lresult {
    match message {
        WM_COMMAND if (w_param & 0xffff) == BUTTON_ID && (w_param >> 16) == BN_CLICKED => {
            let state_ptr = GetWindowLongPtrW(window, GWLP_USERDATA) as *mut AppState;
            if !state_ptr.is_null() {
                start_playback(window, &mut *state_ptr);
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
    use super::{one_second_example_wav, output_device_error, SAMPLE_FRAMES, SAMPLE_RATE};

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
