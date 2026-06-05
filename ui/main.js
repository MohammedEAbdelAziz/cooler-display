const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

document.addEventListener('DOMContentLoaded', async () => {
  // Elements
  const powerSwitch = document.getElementById('power-switch');
  const metricSelect = document.getElementById('metric-select');
  const staticValueGroup = document.getElementById('static-value-group');
  const staticValueInput = document.getElementById('static-value');
  const intervalSlider = document.getElementById('interval-slider');
  const intervalDisplay = document.getElementById('interval-display');
  const previewValue = document.getElementById('preview-value');
  const previewLabel = document.getElementById('preview-label');
  const saveBtn = document.getElementById('save-btn');
  const animSequenceGroup = document.getElementById('anim-sequence-group');
  const animSequence = document.getElementById('anim-sequence');
  const packetSelect = document.getElementById('packet-select');

  let animFrames = [0, 25, 50, 75, 99];
  let currentFrameIndex = 0;
  let animIntervalId = null;
  let intervalMs = 1000;

  function parseAnimSequence(str) {
    return str.split(',').map(s => parseInt(s.trim())).filter(n => !isNaN(n));
  }

  function startAnimLoop() {
    if (animIntervalId) clearInterval(animIntervalId);
    animIntervalId = setInterval(async () => {
      if (metricSelect.value === 'custom_anim') {
        const frame = animFrames[currentFrameIndex];
        currentFrameIndex = (currentFrameIndex + 1) % animFrames.length;
        await invoke('set_mapping', { metric: 'static:' + frame });
      }
    }, intervalMs);
  }

  // Load initial settings from backend
  try {
    const [metric, interval, screenOn, packetType] = await invoke('get_settings');
    
    if (metric.startsWith('static:')) {
      metricSelect.value = 'custom_anim';
    } else {
      metricSelect.value = metric;
    }
    
    if (metricSelect.value === 'custom_anim') {
      animSequenceGroup.style.display = 'block';
    }
    
    powerSwitch.checked = screenOn;
    intervalSlider.value = interval;
    intervalDisplay.textContent = interval;
    intervalMs = interval;
    
    if (packetType !== undefined) {
        packetSelect.value = packetType.toString();
    }
    
    startAnimLoop();
    updatePreviewLabel();
  } catch (error) {
    console.error('Failed to load settings', error);
  }

  function updatePreviewLabel() {
    const selectedText = metricSelect.options[metricSelect.selectedIndex].text;
    previewLabel.textContent = selectedText;
  }

  const rawValueGroup = document.getElementById('raw-value-group');
  const rawValueInput = document.getElementById('raw-value');
  const fullRawGroup = document.getElementById('full-raw-group');
  const rawBytes = Array.from({length: 8}, (_, i) => document.getElementById(`raw-b${i}`));
  const calcChecksumBtn = document.getElementById('calc-checksum-btn');
  const adminWarning = document.getElementById('admin-warning');

  function getRawByteString() {
    return rawBytes.map(input => input.value).join(', ');
  }

  metricSelect.addEventListener('change', async (e) => {
    const val = e.target.value;
    
    animSequenceGroup.style.display = 'none';
    staticValueGroup.classList.add('hidden');
    rawValueGroup.classList.add('hidden');
    fullRawGroup.classList.add('hidden');

    if (val === 'custom_anim') {
      animSequenceGroup.style.display = 'block';
      animFrames = parseAnimSequence(animSequence.value);
      if (animFrames.length === 0) animFrames = [0];
    } else if (val === 'static:') {
      staticValueGroup.classList.remove('hidden');
    } else if (val === 'raw:') {
      rawValueGroup.classList.remove('hidden');
    } else if (val === 'full_raw:') {
      fullRawGroup.classList.remove('hidden');
    }

    let metricValue = val;
    if (val === 'static:') {
      metricValue = `static:${staticValueInput.value}`;
    } else if (val === 'raw:') {
      metricValue = `raw:${rawValueInput.value}`;
    } else if (val === 'full_raw:') {
      metricValue = `full_raw:${getRawByteString()}`;
    } else if (val === 'custom_anim') {
      metricValue = 'custom_anim';
    }

    await invoke('set_mapping', { metric: metricValue });
    updatePreviewLabel();
  });

  animSequence.addEventListener('input', (e) => {
    animFrames = parseAnimSequence(e.target.value);
    if (animFrames.length === 0) animFrames = [0];
  });

  rawValueInput.addEventListener('input', async () => {
    if (metricSelect.value === 'raw:') {
      await invoke('set_mapping', { metric: `raw:${rawValueInput.value}` });
    }
  });

  rawBytes.forEach(input => {
    if (input) {
      input.addEventListener('input', async () => {
        if (metricSelect.value === 'full_raw:') {
          await invoke('set_mapping', { metric: `full_raw:${getRawByteString()}` });
        }
      });
    }
  });

  calcChecksumBtn.addEventListener('click', async () => {
    let bytes = rawBytes.map(input => parseInt((input.value || '').trim(), 16) || 0);
    if (bytes.length >= 7 && bytes[0] === 0x55 && bytes[1] === 0xBB) {
      let len = bytes[2];
      let chkIdx = 4 + len;
      if (chkIdx < bytes.length) {
        let sum = 0;
        for(let i=0; i<chkIdx; i++) sum += (bytes[i] || 0);
        bytes[chkIdx] = sum % 256;
        
        rawBytes.forEach((input, i) => {
           input.value = '0x' + bytes[i].toString(16).padStart(2,'0').toUpperCase();
        });

        if (metricSelect.value === 'full_raw:') {
          await invoke('set_mapping', { metric: `full_raw:${getRawByteString()}` });
        }
      } else {
        alert("Length is too large for the 8-byte layout to automatically calculate a checksum!");
      }
    }
  });

  packetSelect.addEventListener('input', async (e) => {
    const val = parseInt(e.target.value) || 0;
    await invoke('set_packet_type', { packetType: Math.min(255, Math.max(0, val)) });
  });

  // Event Listeners
  powerSwitch.addEventListener('change', async (e) => {
    const isOn = e.target.checked;
    await invoke('set_screen_state', { on: isOn });
    if (!isOn) {
      previewValue.textContent = '';
    }
  });

  staticValueInput.addEventListener('input', async () => {
    if (metricSelect.value === 'static:') {
      const val = Math.min(99, Math.max(0, parseInt(staticValueInput.value) || 0));
      await invoke('set_mapping', { metric: `static:${val}` });
    }
  });

  intervalSlider.addEventListener('input', async (e) => {
    const val = e.target.value;
    intervalDisplay.textContent = val;
    intervalMs = parseInt(val);
    await invoke('set_interval', { interval: intervalMs });
    startAnimLoop();
  });

  saveBtn.addEventListener('click', async () => {
    saveBtn.textContent = 'Saving...';
    try {
      await invoke('save_settings');
      setTimeout(() => {
        saveBtn.textContent = 'Settings Saved!';
        setTimeout(() => {
          saveBtn.textContent = 'Save Settings';
        }, 2000);
      }, 300);
    } catch (err) {
      console.error('Error saving settings:', err);
      saveBtn.textContent = 'Error!';
      setTimeout(() => {
        saveBtn.textContent = 'Save Settings';
      }, 2000);
    }
  });

  // Listen to metrics updates from backend
  listen('metrics_update', (event) => {
    const metrics = event.payload;

    if (metrics.cpu_temp === 45) {
      adminWarning.classList.remove('hidden');
    } else {
      adminWarning.classList.add('hidden');
    }

    // Update Live Preview (only if screen is on)
    if (powerSwitch.checked) {
      previewValue.textContent = metrics.mapped_value.toString().padStart(2, '0');
    }

    // Update Dashboard Values
    document.getElementById('val-cpu-temp').textContent = metrics.cpu_temp;
    document.getElementById('val-gpu-temp').textContent = metrics.gpu_temp;
    document.getElementById('val-cpu-load').textContent = metrics.cpu_load;
    document.getElementById('val-gpu-load').textContent = metrics.gpu_load;
    document.getElementById('val-ram-load').textContent = metrics.ram_load;
    document.getElementById('val-cpu-freq').textContent = (metrics.cpu_freq / 10).toFixed(1);
    document.getElementById('val-gpu-freq').textContent = (metrics.gpu_freq / 10).toFixed(1);

    // Update Dashboard Bars
    document.getElementById('bar-cpu-temp').style.width = `${Math.min(100, (metrics.cpu_temp / 100) * 100)}%`;
    document.getElementById('bar-gpu-temp').style.width = `${Math.min(100, (metrics.gpu_temp / 100) * 100)}%`;
    document.getElementById('bar-cpu-load').style.width = `${metrics.cpu_load}%`;
    document.getElementById('bar-gpu-load').style.width = `${metrics.gpu_load}%`;
    document.getElementById('bar-ram-load').style.width = `${metrics.ram_load}%`;
  });
});
