mod protocol;
mod sensors;

use hidapi::{HidApi, HidDevice};
use protocol::{build_packet, build_screen_state_packet, MetricType};
use sensors::SensorReader;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use std::fs;
use tauri::{AppHandle, Manager, State, Emitter};
use tokio::time::sleep;

#[derive(Clone, Serialize)]
struct SystemMetrics {
    cpu_temp: u16,
    cpu_load: u16,
    cpu_freq: u16,
    gpu_temp: u16,
    gpu_load: u16,
    gpu_freq: u16,
    ram_load: u16,
    mapped_value: u16,
}

#[derive(Serialize, Deserialize, Clone)]
struct AppConfig {
    map_metric: String,
    interval: u64,
    screen_on: bool,
    packet_type: u8,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            map_metric: "cpu_temp".to_string(),
            interval: 1000,
            screen_on: true,
            packet_type: 1,
        }
    }
}

fn load_config() -> AppConfig {
    if let Ok(data) = fs::read_to_string("C:\\ProgramData\\id_cooling_gui_config.json") {
        if let Ok(cfg) = serde_json::from_str(&data) {
            return cfg;
        }
    }
    AppConfig::default()
}

fn save_config(cfg: &AppConfig) {
    if let Ok(data) = serde_json::to_string(cfg) {
        let _ = fs::write("C:\\ProgramData\\id_cooling_gui_config.json", data);
    }
}

struct AppState(Arc<Mutex<AppConfig>>);

#[tauri::command]
fn save_settings(state: State<'_, AppState>) -> Result<(), String> {
    let config = state.0.lock().unwrap();
    save_config(&*config);
    Ok(())
}

#[tauri::command]
fn set_mapping(metric: String, state: State<'_, AppState>) -> Result<(), String> {
    let mut config = state.0.lock().unwrap();
    config.map_metric = metric;
    Ok(())
}

#[tauri::command]
fn set_interval(interval: u64, state: State<'_, AppState>) -> Result<(), String> {
    let mut config = state.0.lock().unwrap();
    config.interval = interval;
    Ok(())
}

#[tauri::command]
fn set_screen_state(on: bool, state: State<'_, AppState>) -> Result<(), String> {
    let mut config = state.0.lock().unwrap();
    config.screen_on = on;
    Ok(())
}

#[tauri::command]
fn set_packet_type(packet_type: u8, state: State<'_, AppState>) -> Result<(), String> {
    let mut config = state.0.lock().unwrap();
    config.packet_type = packet_type;
    Ok(())
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> Result<(String, u64, bool, u8), String> {
    let config = state.0.lock().unwrap();
    Ok((config.map_metric.clone(), config.interval, config.screen_on, config.packet_type))
}

fn get_metric_value(metric: &str, cpu_temp: u16, cpu_load: u16, cpu_freq: u16, gpu_temp: u16, gpu_load: u16, gpu_freq: u16, ram_load: u16) -> u16 {
    if metric.starts_with("static:") {
        if let Some(val_str) = metric.strip_prefix("static:") {
            if let Ok(val) = val_str.parse::<u16>() {
                return val;
            }
        }
    }
    if metric.starts_with("raw:") {
        if let Some(val_str) = metric.strip_prefix("raw:") {
            let parts: Vec<&str> = val_str.split(',').collect();
            if parts.len() == 2 {
                let h = u8::from_str_radix(parts[0].trim().trim_start_matches("0x"), 16).unwrap_or(0);
                let l = u8::from_str_radix(parts[1].trim().trim_start_matches("0x"), 16).unwrap_or(0);
                return ((h as u16) << 8) | (l as u16);
            }
        }
    }
    match metric {
        "cpu_temp" => cpu_temp,
        "cpu_load" => cpu_load,
        "cpu_freq" => cpu_freq / 100,
        "gpu_temp" => gpu_temp,
        "gpu_load" => gpu_load,
        "gpu_freq" => gpu_freq / 100,
        "ram_load" => ram_load,
        _ => 0,
    }
}

fn try_connect(api: &HidApi) -> Option<HidDevice> {
    api.open(0x1A86, 0xE317).ok()
}

fn send_packet(device: &HidDevice, packet: &[u8; 64]) -> Result<(), hidapi::HidError> {
    let mut buf = [0u8; 65];
    buf[0] = 0x00;
    buf[1..65].copy_from_slice(packet);
    device.write(&buf)?;
    Ok(())
}

fn run_background_loop(app_handle: AppHandle, state: Arc<Mutex<AppConfig>>) {
    std::thread::spawn(move || {
        let api_result = HidApi::new();
        if api_result.is_err() {
            eprintln!("Failed to initialize HIDAPI");
            return;
        }
        let api = api_result.unwrap();
        let mut device: Option<HidDevice> = None;
        let mut reader = SensorReader::new();
        let mut last_screen_state = true;

        loop {
            // Read config
            let (map_metric, interval, screen_on, packet_type) = {
                let cfg = state.lock().unwrap();
                (cfg.map_metric.clone(), cfg.interval, cfg.screen_on, cfg.packet_type)
            };

            if device.is_none() {
                device = try_connect(&api);
            }

            reader.refresh();
            let cpu_temp = reader.get_cpu_temp();
            let cpu_load = reader.get_cpu_load();
            let cpu_freq = reader.get_cpu_freq();
            let gpu_temp = reader.get_gpu_temp();
            let gpu_load = reader.get_gpu_load();
            let gpu_freq = reader.get_gpu_freq();
            let ram_load = reader.get_ram_load();

            let mapped_value = get_metric_value(&map_metric, cpu_temp, cpu_load, cpu_freq, gpu_temp, gpu_load, gpu_freq, ram_load);

            if map_metric.starts_with("full_raw:") {
                if let Some(val_str) = map_metric.strip_prefix("full_raw:") {
                    let parts: Vec<&str> = val_str.split(',').collect();
                    let mut packet = [0u8; 64];
                    for (i, part) in parts.iter().enumerate() {
                        if i < 64 {
                            packet[i] = u8::from_str_radix(part.trim().trim_start_matches("0x"), 16).unwrap_or(0);
                        }
                    }
                    if let Some(ref dev) = device {
                        if screen_on {
                            if send_packet(dev, &packet).is_err() {
                                device = None;
                            }
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(interval));
                continue;
            }

            if let Some(ref dev) = device {
                if screen_on != last_screen_state {
                    let packet = build_screen_state_packet(screen_on);
                    if send_packet(dev, &packet).is_err() {
                        device = None;
                        continue;
                    }
                    last_screen_state = screen_on;
                }

                if screen_on {
                    let packet = build_packet(packet_type, mapped_value);
                    if send_packet(dev, &packet).is_err() {
                        device = None;
                    }
                }
            }

            let metrics = SystemMetrics {
                cpu_temp, cpu_load, cpu_freq, gpu_temp, gpu_load, gpu_freq, ram_load, mapped_value
            };
            let _ = app_handle.emit("metrics_update", metrics);

            std::thread::sleep(Duration::from_millis(interval));
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app_config = Arc::new(Mutex::new(load_config()));
    
    let config_clone = Arc::clone(&app_config);

    tauri::Builder::default()
        .manage(AppState(app_config))
        .setup(move |app| {
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }
            
            run_background_loop(app.handle().clone(), config_clone);
            
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            save_settings,
            set_mapping,
            set_interval,
            set_screen_state,
            set_packet_type,
            get_settings
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
