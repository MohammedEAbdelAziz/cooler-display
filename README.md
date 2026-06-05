# ID-COOLING FROZN TD Display Controller

A lightweight, standalone desktop application to control the top-mounted digital display on **ID-COOLING FROZN TD** series CPU coolers (including the FROZN A410 TD, A620 TD, A720 TD, and FX360 TD).

This driver is a **complete replacement** for the official ID-COOLING software, featuring a beautiful glassmorphic dark-mode UI and deep low-level USB packet control.

---

## Features

- **Custom Sensor Mapping:** Map any sensor metric (CPU Temp, GPU Temp, CPU Load, GPU Load, RAM Usage) or a static value to the digital display.
- **Experimental Raw Packet Builder:** Interactively construct and send 64-byte HID packets directly to the display's microcontroller to reverse-engineer and discover hidden firmware modes. Auto-calculates checksums for you.
- **Custom Animation Sequences:** Set up a list of numbers for the screen to cycle through automatically to simulate animations (e.g., bouncing lines or spinning patterns).
- **Multiple Temperature Backends:**
  - NVIDIA NVML (GPU)
  - WMI LibreHardwareMonitor/OpenHardwareMonitor (CPU & GPU)
  - Built-in `LibreHardwareMonitorLib.dll` and `HidSharp.dll` support for direct motherboard CPU temperature reads.
- **Zero Configuration:** Automatically searches for and connects to the display, handles hot-plugging, and runs smoothly in the system background.

---

## Project Structure

This project uses a decoupled vanilla frontend and a Rust backend:

- **`ui/`**: Contains the frontend interface. Built purely with vanilla HTML, CSS, and JavaScript. No Node.js or `npm` build steps required.
- **`src-tauri/`**: Contains the Rust backend powered by Tauri. It manages the low-level HID communication, system sensor reading (via WMI, NVML, and LibreHardwareMonitorLib), and the background update loop.

---

## Installation & Launch

Since this is built with Tauri (Rust + vanilla web frontend), you can compile and run it directly without Node.js:

1. Ensure the official ID-COOLING software is **closed** (otherwise, the app will not be able to connect to the display USB port).
2. Ensure you have [Rust](https://rustup.rs/) and the Tauri CLI installed:
   ```powershell
   cargo install tauri-cli
   ```
3. Open a terminal in this directory and run:
   ```powershell
   cargo tauri dev
   ```
4. A sleek desktop window will open allowing you to configure the screen in real-time.

---

## Reverse Engineering Notes

Through testing, we've mapped out the 64-byte USB HID packet structure the cooler expects. Exactly 64 bytes are transmitted every update, but only the first 7 bytes contain data (the rest are `0x00` padding):

- **Byte 0:** `0x55` (Header Magic Number)
- **Byte 1:** `0xBB` (Header Magic Number)
- **Byte 2:** `0x02` (Payload Length: tells the device there are 2 bytes of data)
- **Byte 3:** `0x01` (Flag / Mode. `0x01` turns the screen on, all other values turn it off)
- **Byte 4:** Value High (High byte of a 16-bit integer. The hardware appears to ignore this, meaning values >99 are simply modulo'd down to fit the 2-digit screen).
- **Byte 5:** Value Low (The actual number 0-99 to be drawn on the screen).
- **Byte 6:** Checksum (Sum of Bytes 0-5 modulo 256).

### Hardware Limitations
- Individual 7-segment LED control is **impossible** via software. The firmware rigidly expects an integer value (0-99) and the microcontroller handles drawing the segments.
- The `°C` symbol is hardwired to the power phase of the display. It cannot be disabled via software packet flags.

---

## Troubleshooting

- **Error: `Failed to open ID-COOLING display`**
  This means another application is holding a connection to the display. Make sure the official ID-COOLING application is closed and not running in the system tray.
- **CPU Temperature stuck at 45°C**
  The driver falls back to 45°C if it cannot access WMI thermal zones or the official driver DLLs. Ensure you run the application as **Administrator** so the backend can query the CPU package thermals directly from the motherboard. Alternatively, run [LibreHardwareMonitor](https://librehardwaremonitor.github.io/) in the background.
