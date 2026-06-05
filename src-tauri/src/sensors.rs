use sysinfo::System;
use std::process::{Command, Child, Stdio};
use std::io::{BufReader, BufRead};
use std::sync::{Arc, Mutex};
use std::thread;

#[cfg(target_os = "windows")]
use wmi::{COMLibrary, WMIConnection};
#[cfg(target_os = "windows")]
use serde::Deserialize;

#[cfg(target_os = "windows")]
#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "PascalCase")]
#[allow(dead_code)]
struct LhmSensor {
    name: String,
    value: f32,
    sensor_type: String,
    parent: String,
}

#[cfg(target_os = "windows")]
#[derive(Deserialize, Debug)]
#[serde(rename_all = "PascalCase")]
struct ThermalZoneInfo {
    high_precision_temperature: u32,
}

#[cfg(target_os = "windows")]
#[derive(Deserialize, Debug)]
#[serde(rename_all = "PascalCase")]
struct MsAcpiThermalZone {
    current_temperature: u32,
}

#[cfg(target_os = "windows")]
#[derive(Deserialize, Debug)]
#[serde(rename_all = "PascalCase")]
struct Win32Processor {
    current_clock_speed: u32,
}

pub struct SensorReader {
    sys: System,
    #[cfg(target_os = "windows")]
    com_lib: Option<COMLibrary>,
    nvml: Option<nvml_wrapper::Nvml>,
    cpu_temp: Arc<Mutex<u16>>,
    _child: Option<Child>,
}

impl Drop for SensorReader {
    fn drop(&mut self) {
        if let Some(mut child) = self._child.take() {
            let _ = child.kill();
        }
    }
}

impl SensorReader {
    pub fn new() -> Self {
        let mut sys = System::new_all();
        sys.refresh_all();

        // Initialize NVML for NVIDIA GPUs
        let nvml = nvml_wrapper::Nvml::init().ok();
        if nvml.is_some() {
            println!("NVIDIA GPU monitoring initialized (NVML).");
        }

        #[cfg(target_os = "windows")]
        let com_lib = COMLibrary::new().ok();

        let cpu_temp = Arc::new(Mutex::new(0u16));
        let mut child_proc: Option<Child> = None;

        #[cfg(target_os = "windows")]
        {
            let current_exe = std::env::current_exe().unwrap_or_default();
            let exe_dir = current_exe.parent().unwrap_or(std::path::Path::new(""));
            let dll_path = exe_dir.join("LibreHardwareMonitorLib.dll");
            
            // Fallback for development if not in the same folder as exe
            let final_dll_path = if dll_path.exists() {
                dll_path.to_string_lossy().to_string()
            } else {
                "LibreHardwareMonitorLib.dll".to_string()
            };

            // Inline PowerShell script that loads the bundled LibreHardwareMonitor DLL
            // and queries CPU temp in a loop.
            let script = format!(r#"
$ErrorActionPreference = 'Stop'
try {{
    $dll = '{}'
    if (-not (Test-Path $dll)) {{
        Write-Output "TEMP_ERROR: LibreHardwareMonitorLib.dll not found at $dll"
        Exit
    }}

    [System.Reflection.Assembly]::LoadFrom($dll) | Out-Null
    $computer = New-Object LibreHardwareMonitor.Hardware.Computer
    $computer.IsCpuEnabled = $true
    $computer.Open()

    while ($true) {{
        $cpu = $computer.Hardware | Where-Object {{ $_.HardwareType -eq 'Cpu' }}
        if ($cpu) {{
            $cpu.Update()
            $tempSensor = $cpu.Sensors | Where-Object {{ $_.SensorType -eq 'Temperature' -and $_.Name -match 'Package|Core Average' }}
            if (-not $tempSensor) {{
                $tempSensor = $cpu.Sensors | Where-Object {{ $_.SensorType -eq 'Temperature' }} | Select-Object -First 1
            }}
            if ($tempSensor -and $tempSensor.Value -gt 0) {{
                Write-Output "TEMP:$([Math]::Ceiling($tempSensor.Value))"
            }}
        }}
        Start-Sleep -Seconds 1
    }}
}} catch {{
    Write-Output "TEMP_ERROR:$($_.Exception.Message)"
}} finally {{
    if ($computer) {{ $computer.Close() }}
}}
"#, final_dll_path);

            let mut cmd = Command::new("powershell");
            cmd.arg("-NoProfile")
               .arg("-NonInteractive")
               .arg("-Command")
               .arg(&script)
               .stdout(Stdio::piped())
               .stderr(Stdio::null());

            // Hide the console window of the spawned PowerShell child process on Windows
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            cmd.creation_flags(CREATE_NO_WINDOW);

            if let Ok(mut child) = cmd.spawn() {
                if let Some(stdout) = child.stdout.take() {
                    let temp_clone = Arc::clone(&cpu_temp);
                    thread::spawn(move || {
                        let reader = BufReader::new(stdout);
                        for line in reader.lines().flatten() {
                            if line.starts_with("TEMP:") {
                                if let Some(temp_str) = line.strip_prefix("TEMP:") {
                                    if let Ok(temp_val) = temp_str.parse::<u16>() {
                                        if let Ok(mut lock) = temp_clone.lock() {
                                            *lock = temp_val;
                                        }
                                    }
                                }
                            } else if line.starts_with("TEMP_ERROR:") {
                                eprintln!("[CPU SENSOR ERROR] {}", line.strip_prefix("TEMP_ERROR:").unwrap_or(&line));
                            }
                        }
                    });
                    child_proc = Some(child);
                    println!("Embedded LibreHardwareMonitor CPU temperature monitor initialized successfully.");
                }
            }
        }

        SensorReader {
            sys,
            #[cfg(target_os = "windows")]
            com_lib,
            nvml,
            cpu_temp,
            _child: child_proc,
        }
    }

    /// Refresh CPU and memory usage info
    pub fn refresh(&mut self) {
        self.sys.refresh_cpu_all();
        self.sys.refresh_memory();
    }

    /// Get average CPU usage percentage (0-100)
    pub fn get_cpu_load(&mut self) -> u16 {
        self.sys.global_cpu_usage().round() as u16
    }

    /// Get max CPU frequency in MHz
    pub fn get_cpu_freq(&mut self) -> u16 {
        #[cfg(target_os = "windows")]
        {
            if let Some(com) = self.com_lib {
                if let Ok(wmi_conn) = WMIConnection::new(com) {
                    let results: Result<Vec<Win32Processor>, _> = wmi_conn.raw_query("SELECT CurrentClockSpeed FROM Win32_Processor");
                    if let Ok(procs) = results {
                        if let Some(p) = procs.first() {
                            return p.current_clock_speed as u16;
                        }
                    }
                }
            }
        }
        
        let cpus = self.sys.cpus();
        if !cpus.is_empty() {
            let max: u64 = cpus.iter().map(|cpu| cpu.frequency()).max().unwrap_or(0);
            max as u16
        } else {
            0
        }
    }

    /// Get RAM usage percentage (0-100)
    pub fn get_ram_load(&mut self) -> u16 {
        let total = self.sys.total_memory();
        let used = self.sys.used_memory();
        if total > 0 {
            ((used as f64 / total as f64) * 100.0).round() as u16
        } else {
            0
        }
    }

    /// Get GPU usage percentage (0-100)
    pub fn get_gpu_load(&mut self) -> u16 {
        // Try NVML first
        if let Some(ref nvml) = self.nvml {
            if let Ok(device) = nvml.device_by_index(0) {
                if let Ok(rates) = device.utilization_rates() {
                    return rates.gpu as u16;
                }
            }
        }

        // Windows LHM/OHM WMI Fallback
        #[cfg(target_os = "windows")]
        {
            if let Some(com) = self.com_lib {
                if let Some(val) = get_lhm_gpu_sensor(com, "Load", Some("Core")) {
                    return val.round() as u16;
                }
            }
        }

        0
    }

    /// Get GPU temperature in °C
    pub fn get_gpu_temp(&mut self) -> u16 {
        // Try NVML first
        if let Some(ref nvml) = self.nvml {
            if let Ok(device) = nvml.device_by_index(0) {
                if let Ok(temp) = device.temperature(nvml_wrapper::enum_wrappers::device::TemperatureSensor::Gpu) {
                    return temp as u16;
                }
            }
        }

        // Windows LHM/OHM WMI Fallback
        #[cfg(target_os = "windows")]
        {
            if let Some(com) = self.com_lib {
                if let Some(val) = get_lhm_gpu_sensor(com, "Temperature", Some("Core")) {
                    return val.round() as u16;
                }
            }
        }

        0
    }

    /// Get GPU core clock frequency in MHz
    pub fn get_gpu_freq(&mut self) -> u16 {
        // Try NVML first
        if let Some(ref nvml) = self.nvml {
            if let Ok(device) = nvml.device_by_index(0) {
                if let Ok(clock) = device.clock(nvml_wrapper::enum_wrappers::device::Clock::Graphics, nvml_wrapper::enum_wrappers::device::ClockId::Current) {
                    return clock as u16;
                }
            }
        }

        // Windows LHM/OHM WMI Fallback
        #[cfg(target_os = "windows")]
        {
            if let Some(com) = self.com_lib {
                if let Some(val) = get_lhm_gpu_sensor(com, "Clock", Some("Core")) {
                    return val.round() as u16;
                }
            }
        }

        0
    }

    /// Get CPU temperature in °C
    pub fn get_cpu_temp(&mut self) -> u16 {
        // 1. Try reading the value from the background PowerShell DLL helper thread
        if let Ok(lock) = self.cpu_temp.lock() {
            if *lock > 0 {
                return *lock;
            }
        }

        // 2. Try LibreHardwareMonitor WMI fallback
        #[cfg(target_os = "windows")]
        {
            if let Some(com) = self.com_lib {
                if let Some(temp) = get_lhm_temp_with_namespace(com, "root\\LibreHardwareMonitor") {
                    return temp;
                }
                if let Some(temp) = get_lhm_temp_with_namespace(com, "root\\OpenHardwareMonitor") {
                    return temp;
                }
                
                // 3. Fallback to MSAcpi_ThermalZoneTemperature
                if let Ok(wmi_conn) = WMIConnection::with_namespace_path("root\\wmi", com) {
                    let results: Result<Vec<MsAcpiThermalZone>, _> = wmi_conn
                        .raw_query("SELECT CurrentTemperature FROM MSAcpi_ThermalZoneTemperature");
                    if let Ok(zones) = results {
                        for zone in zones {
                            let kelvin = zone.current_temperature as f64 / 10.0;
                            let celsius = kelvin - 273.15;
                            // Ignore generic static 17C or 27C defaults
                            if celsius > 28.0 && celsius < 120.0 {
                                return celsius.round() as u16;
                            }
                        }
                    }
                }

                // 4. Fallback to standard ThermalZone WMI Performance Counters
                if let Ok(wmi_conn) = WMIConnection::new(com) {
                    let results: Result<Vec<ThermalZoneInfo>, _> = wmi_conn
                        .raw_query("SELECT HighPrecisionTemperature FROM Win32_PerfFormattedData_Counters_ThermalZoneInformation");
                    if let Ok(zones) = results {
                        for zone in zones {
                            if zone.high_precision_temperature > 0 {
                                let kelvin = zone.high_precision_temperature as f64 / 10.0;
                                let celsius = kelvin - 273.15;
                                if celsius > 28.0 && celsius < 120.0 {
                                    return celsius.round() as u16;
                                }
                            }
                        }
                    }
                }
            }
        }

        #[cfg(target_os = "linux")]
        {
            if let Ok(entries) = std::fs::read_dir("/sys/class/thermal") {
                for entry in entries.flatten() {
                    if let Some(name) = entry.file_name().to_str() {
                        if name.starts_with("thermal_zone") {
                            let temp_path = entry.path().join("temp");
                            if let Ok(temp_str) = std::fs::read_to_string(temp_path) {
                                if let Ok(temp_val) = temp_str.trim().parse::<i32>() {
                                    let celsius = temp_val / 1000;
                                    if celsius > 0 && celsius < 120 {
                                        return celsius as u16;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // Default static fallback
        45
    }
}

#[cfg(target_os = "windows")]
fn get_lhm_temp_with_namespace(com_lib: COMLibrary, namespace: &str) -> Option<u16> {
    let wmi_conn = WMIConnection::with_namespace_path(namespace, com_lib).ok()?;
    let results: Vec<LhmSensor> = wmi_conn
        .raw_query("SELECT Name, Value, SensorType, Parent FROM Sensor WHERE SensorType = 'Temperature' AND Parent LIKE '%cpu%'")
        .ok()?;
    
    if let Some(sensor) = results.iter().find(|s| s.name.contains("Package")) {
        return Some(sensor.value.round() as u16);
    }
    if let Some(sensor) = results.first() {
        return Some(sensor.value.round() as u16);
    }
    None
}

#[cfg(target_os = "windows")]
fn get_lhm_gpu_sensor(com_lib: COMLibrary, sensor_type: &str, name_substring: Option<&str>) -> Option<f32> {
    for ns in &["root\\LibreHardwareMonitor", "root\\OpenHardwareMonitor"] {
        if let Ok(wmi_conn) = WMIConnection::with_namespace_path(*ns, com_lib) {
            let query = format!(
                "SELECT Name, Value, SensorType, Parent FROM Sensor WHERE SensorType = '{}' AND Parent LIKE '%gpu%'",
                sensor_type
            );
            if let Ok(results) = wmi_conn.raw_query::<LhmSensor>(&query) {
                if let Some(sub) = name_substring {
                    if let Some(sensor) = results.iter().find(|s| s.name.to_lowercase().contains(&sub.to_lowercase())) {
                        return Some(sensor.value);
                    }
                }
                if let Some(sensor) = results.first() {
                    return Some(sensor.value);
                }
            }
        }
    }
    None
}
