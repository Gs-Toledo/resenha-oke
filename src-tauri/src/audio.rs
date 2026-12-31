use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, SampleFormat, Stream, SupportedStreamConfig};

use crate::models::{AudioDeviceInfo, MicMode, PlaybackSnapshot};

/// Lock-free bounded SPSC ring buffer for real-time WASAPI audio callbacks (zero allocations, zero Mutex).
pub struct SpscRing {
    buf: Vec<AtomicU32>,
    mask: usize,
    head: AtomicUsize, // read cursor
    tail: AtomicUsize, // write cursor
}

impl SpscRing {
    pub fn new(min_capacity: usize) -> Self {
        let cap = min_capacity.max(2).next_power_of_two();
        let mut buf = Vec::with_capacity(cap);
        for _ in 0..cap {
            buf.push(AtomicU32::new(0));
        }
        Self {
            buf,
            mask: cap - 1,
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
        }
    }

    pub fn len(&self) -> usize {
        self.tail
            .load(Ordering::Acquire)
            .wrapping_sub(self.head.load(Ordering::Acquire))
    }

    pub fn push(&self, sample: f32) {
        let tail = self.tail.load(Ordering::Relaxed);
        let head = self.head.load(Ordering::Acquire);
        if tail.wrapping_sub(head) >= self.buf.len() {
            // Advance head by 1 to drop oldest sample cleanly without stalling RT audio
            self.head.store(head.wrapping_add(1), Ordering::Release);
        }
        self.buf[tail & self.mask].store(sample.to_bits(), Ordering::Relaxed);
        self.tail.store(tail.wrapping_add(1), Ordering::Release);
    }

    pub fn pop(&self) -> Option<f32> {
        let head = self.head.load(Ordering::Relaxed);
        let tail = self.tail.load(Ordering::Acquire);
        if head == tail {
            return None;
        }
        let bits = self.buf[head & self.mask].load(Ordering::Relaxed);
        self.head.store(head.wrapping_add(1), Ordering::Release);
        Some(f32::from_bits(bits))
    }

    pub fn clear(&self) {
        let tail = self.tail.load(Ordering::Acquire);
        self.head.store(tail, Ordering::Release);
    }

    pub fn trim_to(&self, max_keep: usize) {
        let tail = self.tail.load(Ordering::Acquire);
        let head = self.head.load(Ordering::Relaxed);
        let len = tail.wrapping_sub(head);
        if len > max_keep {
            self.head
                .store(tail.wrapping_sub(max_keep), Ordering::Release);
        }
    }
}

/// Real-time linear resampler bridging mismatched Windows mic vs speaker sample rates (e.g., 16kHz -> 48kHz).
pub struct MicResampler {
    ratio: f64, // input_rate / output_rate
    phase: f64,
    prev: f32,
    has_prev: bool,
}

impl MicResampler {
    pub fn new(input_rate: u32, output_rate: u32) -> Self {
        let ratio = if output_rate > 0 && input_rate > 0 {
            input_rate as f64 / output_rate as f64
        } else {
            1.0
        };
        Self {
            ratio,
            phase: 0.0,
            prev: 0.0,
            has_prev: false,
        }
    }

    pub fn push_sample<F: FnMut(f32)>(&mut self, sample: f32, mut emit: F) {
        if !self.has_prev {
            self.prev = sample;
            self.has_prev = true;
            return;
        }
        while self.phase < 1.0 {
            let t = self.phase as f32;
            emit(self.prev + (sample - self.prev) * t);
            self.phase += self.ratio;
        }
        self.phase -= 1.0;
        self.prev = sample;
    }

    pub fn push_block<F: FnMut(f32)>(&mut self, block: &[f32], mut emit: F) {
        for &s in block {
            self.push_sample(s, &mut emit);
        }
    }
}

pub struct SimpleReverb {
    buf: Vec<f32>,
    idx: usize,
    feedback: f32,
    wet: f32,
}

impl SimpleReverb {
    pub fn new(sample_rate: u32) -> Self {
        let delay_samples = ((sample_rate as f32) * 0.085).round().max(1.0) as usize;
        Self {
            buf: vec![0.0; delay_samples],
            idx: 0,
            feedback: 0.28,
            wet: 0.24,
        }
    }

    pub fn process(&mut self, sample: f32) -> f32 {
        let delayed = self.buf[self.idx];
        let write = (sample + delayed * self.feedback).clamp(-1.5, 1.5);
        self.buf[self.idx] = write;
        self.idx = (self.idx + 1) % self.buf.len();
        sample + delayed * self.wet
    }
}

fn soft_clip(x: f32) -> f32 {
    if x.abs() <= 0.85 {
        x
    } else {
        x.tanh()
    }
}

pub fn mix_frame(
    inst_l: f32,
    inst_r: f32,
    voc_l: f32,
    voc_r: f32,
    mic_mono: f32,
    music_vol: f32,
    guide_vol: f32,
    mic_vol: f32,
    mic_muted: bool,
) -> (f32, f32) {
    let mic = if mic_muted { 0.0 } else { mic_mono * mic_vol };
    let raw_l = (inst_l * music_vol) + (voc_l * guide_vol) + mic;
    let raw_r = (inst_r * music_vol) + (voc_r * guide_vol) + mic;
    (soft_clip(raw_l), soft_clip(raw_r))
}

pub fn list_audio_devices() -> (Vec<AudioDeviceInfo>, Vec<AudioDeviceInfo>) {
    let host = cpal::default_host();

    let default_in = host.default_input_device().and_then(|d| d.name().ok());
    let default_out = host.default_output_device().and_then(|d| d.name().ok());

    let inputs = host
        .input_devices()
        .map(|devs| {
            devs.filter_map(|d| d.name().ok())
                .map(|name| AudioDeviceInfo {
                    is_default: default_in.as_deref() == Some(name.as_str()),
                    name,
                })
                .collect()
        })
        .unwrap_or_default();

    let outputs = host
        .output_devices()
        .map(|devs| {
            devs.filter_map(|d| d.name().ok())
                .map(|name| AudioDeviceInfo {
                    is_default: default_out.as_deref() == Some(name.as_str()),
                    name,
                })
                .collect()
        })
        .unwrap_or_default();

    (inputs, outputs)
}

struct LoadedStems {
    inst_l: Vec<f32>,
    inst_r: Vec<f32>,
    voc_l: Vec<f32>,
    voc_r: Vec<f32>,
    sample_rate: u32,
    duration_sec: f64,
}

struct SharedAudioState {
    stems: Mutex<Option<Arc<LoadedStems>>>,
    is_playing: AtomicBool,
    finished: AtomicBool,
    generation: AtomicU64,
    cursor_bits: AtomicU64,
    output_sample_rate: AtomicU32,
    music_vol_bits: AtomicU32,
    guide_vol_bits: AtomicU32,
    mic_vol_bits: AtomicU32,
    mic_muted: AtomicBool,
    mic_reverb: AtomicBool,
    mic_active: AtomicBool,
    mic_ring: SpscRing,
}

impl SharedAudioState {
    fn new() -> Self {
        Self {
            stems: Mutex::new(None),
            is_playing: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            cursor_bits: AtomicU64::new(0.0f64.to_bits()),
            output_sample_rate: AtomicU32::new(48000),
            music_vol_bits: AtomicU32::new(1.0f32.to_bits()),
            guide_vol_bits: AtomicU32::new(0.0f32.to_bits()),
            mic_vol_bits: AtomicU32::new(0.85f32.to_bits()),
            mic_muted: AtomicBool::new(false),
            mic_reverb: AtomicBool::new(false),
            mic_active: AtomicBool::new(false),
            mic_ring: SpscRing::new(16384),
        }
    }

    fn cursor(&self) -> f64 {
        f64::from_bits(self.cursor_bits.load(Ordering::Acquire))
    }

    fn set_cursor_new_gen(&self, val: f64) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.cursor_bits.store(val.to_bits(), Ordering::Release);
    }
}

enum StreamCmd {
    EnsureOutput {
        output_device: Option<String>,
        reply: Sender<Result<(), String>>,
    },
    ConfigureMic {
        mode: MicMode,
        input_device: Option<String>,
        output_device: Option<String>,
        reply: Sender<Result<(), String>>,
    },
}

pub struct AudioEngine {
    shared: Arc<SharedAudioState>,
    cmd_tx: Mutex<Sender<StreamCmd>>,
}

impl AudioEngine {
    pub fn new() -> Self {
        let shared = Arc::new(SharedAudioState::new());
        let (tx, rx) = mpsc::channel::<StreamCmd>();
        let worker_shared = Arc::clone(&shared);

        std::thread::spawn(move || {
            let mut output_stream: Option<Stream> = None;
            let mut input_stream: Option<Stream> = None;
            let mut current_output_name: Option<String> = None;

            while let Ok(cmd) = rx.recv() {
                match cmd {
                    StreamCmd::EnsureOutput {
                        output_device,
                        reply,
                    } => {
                        if output_stream.is_some() && current_output_name == output_device {
                            let _ = reply.send(Ok(()));
                            continue;
                        }
                        output_stream = None;
                        match start_output_stream(
                            Arc::clone(&worker_shared),
                            output_device.as_deref(),
                        ) {
                            Ok(stream) => {
                                current_output_name = output_device;
                                output_stream = Some(stream);
                                let _ = reply.send(Ok(()));
                            }
                            Err(e) => {
                                let _ = reply.send(Err(e));
                            }
                        }
                    }
                    StreamCmd::ConfigureMic {
                        mode,
                        input_device,
                        output_device,
                        reply,
                    } => {
                        input_stream = None;
                        worker_shared.mic_ring.clear();

                        match mode {
                            MicMode::Speaker => {
                                worker_shared.mic_active.store(false, Ordering::SeqCst);
                                let _ = reply.send(Ok(()));
                            }
                            MicMode::Notebook => {
                                if output_stream.is_none() || current_output_name != output_device {
                                    output_stream = None;
                                    match start_output_stream(
                                        Arc::clone(&worker_shared),
                                        output_device.as_deref(),
                                    ) {
                                        Ok(s) => {
                                            current_output_name = output_device.clone();
                                            output_stream = Some(s);
                                        }
                                        Err(e) => {
                                            worker_shared
                                                .mic_active
                                                .store(false, Ordering::SeqCst);
                                            let _ = reply.send(Err(e));
                                            continue;
                                        }
                                    }
                                }

                                let out_rate =
                                    worker_shared.output_sample_rate.load(Ordering::Acquire);
                                match start_input_stream(
                                    Arc::clone(&worker_shared),
                                    input_device.as_deref(),
                                    out_rate,
                                ) {
                                    Ok(s) => {
                                        input_stream = Some(s);
                                        worker_shared.mic_active.store(true, Ordering::SeqCst);
                                        let _ = reply.send(Ok(()));
                                    }
                                    Err(e) => {
                                        worker_shared.mic_active.store(false, Ordering::SeqCst);
                                        let _ = reply.send(Err(e));
                                    }
                                }
                            }
                        }
                    }
                }
            }
            drop(input_stream);
            drop(output_stream);
        });

        Self {
            shared,
            cmd_tx: Mutex::new(tx),
        }
    }

    pub fn load_stems(
        &self,
        instrumental: &Path,
        vocals: &Path,
        output_device: Option<String>,
    ) -> Result<f64, String> {
        let (inst_l, inst_r, sr) = read_wav_stereo_f32(instrumental)?;
        let (voc_l, voc_r, _sr2) = read_wav_stereo_f32(vocals)?;
        let len = inst_l.len().min(voc_l.len());
        let duration_sec = if sr > 0 {
            len as f64 / sr as f64
        } else {
            0.0
        };

        let loaded = Arc::new(LoadedStems {
            inst_l: inst_l[..len].to_vec(),
            inst_r: inst_r[..len].to_vec(),
            voc_l: voc_l[..len].to_vec(),
            voc_r: voc_r[..len].to_vec(),
            sample_rate: sr,
            duration_sec,
        });

        self.shared.is_playing.store(false, Ordering::SeqCst);
        self.shared.finished.store(false, Ordering::SeqCst);
        self.shared.set_cursor_new_gen(0.0);
        if let Ok(mut guard) = self.shared.stems.lock() {
            *guard = Some(loaded);
        }

        self.ensure_output(output_device)?;
        Ok(duration_sec)
    }

    fn ensure_output(&self, output_device: Option<String>) -> Result<(), String> {
        let (tx, rx) = mpsc::channel();
        if let Ok(cmd_tx) = self.cmd_tx.lock() {
            cmd_tx
                .send(StreamCmd::EnsureOutput {
                    output_device,
                    reply: tx,
                })
                .map_err(|_| "Thread de áudio encerrada.".to_string())?;
        }
        rx.recv()
            .map_err(|_| "Sem resposta da thread de áudio.".to_string())?
    }

    pub fn play(&self) {
        if self.shared.finished.load(Ordering::SeqCst) {
            self.shared.set_cursor_new_gen(0.0);
            self.shared.finished.store(false, Ordering::SeqCst);
        }
        self.shared.is_playing.store(true, Ordering::SeqCst);
    }

    pub fn pause(&self) {
        self.shared.is_playing.store(false, Ordering::SeqCst);
    }

    pub fn stop(&self) {
        self.shared.is_playing.store(false, Ordering::SeqCst);
        self.shared.finished.store(false, Ordering::SeqCst);
        self.shared.set_cursor_new_gen(0.0);
        if let Ok(mut guard) = self.shared.stems.lock() {
            *guard = None;
        }
    }

    pub fn seek(&self, sec: f64) {
        if let Ok(guard) = self.shared.stems.lock() {
            if let Some(ref stems) = *guard {
                let max_sample = stems.inst_l.len().saturating_sub(1) as f64;
                let target = (sec.max(0.0) * stems.sample_rate as f64).min(max_sample);
                self.shared.set_cursor_new_gen(target);
                self.shared.finished.store(false, Ordering::SeqCst);
            }
        }
    }

    pub fn set_volumes(
        &self,
        music: f32,
        guide_vocal: f32,
        mic: f32,
        mic_muted: bool,
        mic_reverb: bool,
    ) {
        self.shared
            .music_vol_bits
            .store(music.clamp(0.0, 1.5).to_bits(), Ordering::Relaxed);
        self.shared
            .guide_vol_bits
            .store(guide_vocal.clamp(0.0, 1.5).to_bits(), Ordering::Relaxed);
        self.shared
            .mic_vol_bits
            .store(mic.clamp(0.0, 2.0).to_bits(), Ordering::Relaxed);
        self.shared.mic_muted.store(mic_muted, Ordering::Relaxed);
        self.shared.mic_reverb.store(mic_reverb, Ordering::Relaxed);
    }

    pub fn set_mic_settings(&self, mic_vol: f32, mic_reverb: bool) {
        self.shared
            .mic_vol_bits
            .store(mic_vol.clamp(0.0, 2.0).to_bits(), Ordering::Relaxed);
        self.shared.mic_reverb.store(mic_reverb, Ordering::Relaxed);
    }

    pub fn configure_mic(
        &self,
        mode: MicMode,
        input_device: Option<String>,
        output_device: Option<String>,
    ) -> Result<(), String> {
        let (tx, rx) = mpsc::channel();
        if let Ok(cmd_tx) = self.cmd_tx.lock() {
            cmd_tx
                .send(StreamCmd::ConfigureMic {
                    mode,
                    input_device,
                    output_device,
                    reply: tx,
                })
                .map_err(|_| "Thread de áudio encerrada.".to_string())?;
        }
        rx.recv()
            .map_err(|_| "Sem resposta da thread de áudio.".to_string())?
    }

    pub fn snapshot(&self) -> PlaybackSnapshot {
        let (duration_sec, position_sec) = if let Ok(guard) = self.shared.stems.lock() {
            if let Some(ref stems) = *guard {
                let pos = if stems.sample_rate > 0 {
                    self.shared.cursor() / stems.sample_rate as f64
                } else {
                    0.0
                };
                (stems.duration_sec, pos.min(stems.duration_sec))
            } else {
                (0.0, 0.0)
            }
        } else {
            (0.0, 0.0)
        };

        PlaybackSnapshot {
            is_playing: self.shared.is_playing.load(Ordering::Relaxed),
            position_sec,
            duration_sec,
            finished: self.shared.finished.load(Ordering::Relaxed),
            mic_active: self.shared.mic_active.load(Ordering::Relaxed),
        }
    }
}

fn read_wav_stereo_f32(path: &Path) -> Result<(Vec<f32>, Vec<f32>, u32), String> {
    let mut reader = hound::WavReader::open(path)
        .map_err(|e| format!("Falha ao abrir WAV {:?}: {}", path, e))?;
    let spec = reader.spec();
    let samples: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Int => {
            let scale = (1u64 << (spec.bits_per_sample - 1)) as f32;
            reader
                .samples::<i32>()
                .map(|s| s.map(|v| v as f32 / scale))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("Erro ao decodificar WAV: {}", e))?
        }
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("Erro ao decodificar WAV float: {}", e))?,
    };
    let ch = spec.channels.max(1) as usize;
    let frames = samples.len() / ch;
    let mut l = Vec::with_capacity(frames);
    let mut r = Vec::with_capacity(frames);
    for f in 0..frames {
        l.push(samples[f * ch]);
        r.push(if ch >= 2 {
            samples[f * ch + 1]
        } else {
            samples[f * ch]
        });
    }
    Ok((l, r, spec.sample_rate))
}

fn pick_output_device(name: Option<&str>) -> Result<Device, String> {
    let host = cpal::default_host();
    if let Some(target) = name {
        if let Ok(devs) = host.output_devices() {
            for dev in devs {
                if dev.name().ok().as_deref() == Some(target) {
                    return Ok(dev);
                }
            }
        }
    }
    host.default_output_device()
        .ok_or_else(|| "Nenhum dispositivo de saída de áudio encontrado no Windows.".to_string())
}

fn pick_input_device(name: Option<&str>) -> Result<Device, String> {
    let host = cpal::default_host();
    if let Some(target) = name {
        if let Ok(devs) = host.input_devices() {
            for dev in devs {
                if dev.name().ok().as_deref() == Some(target) {
                    return Ok(dev);
                }
            }
        }
    }
    host.default_input_device()
        .ok_or_else(|| "Nenhum microfone encontrado no Windows.".to_string())
}

fn start_output_stream(
    shared: Arc<SharedAudioState>,
    device_name: Option<&str>,
) -> Result<Stream, String> {
    let device = pick_output_device(device_name)?;
    let config: SupportedStreamConfig = device
        .default_output_config()
        .map_err(|e| format!("Falha ao ler configuração de saída de áudio: {}", e))?;
    let sample_format = config.sample_format();
    let stream_cfg: cpal::StreamConfig = config.into();
    let channels = stream_cfg.channels as usize;
    let out_rate = stream_cfg.sample_rate.0 as f64;
    shared
        .output_sample_rate
        .store(stream_cfg.sample_rate.0, Ordering::Release);

    let mut reverb = SimpleReverb::new(stream_cfg.sample_rate.0);
    let err_fn = |err| eprintln!("Erro no stream de saída de áudio: {}", err);

    let stream = match sample_format {
        SampleFormat::F32 => device.build_output_stream(
            &stream_cfg,
            move |data: &mut [f32], _| {
                render_output_frames(data, channels, out_rate, &shared, &mut reverb, |v| v);
            },
            err_fn,
            None,
        ),
        SampleFormat::I16 => device.build_output_stream(
            &stream_cfg,
            move |data: &mut [i16], _| {
                render_output_frames(data, channels, out_rate, &shared, &mut reverb, |v| {
                    (v.clamp(-1.0, 1.0) * i16::MAX as f32) as i16
                });
            },
            err_fn,
            None,
        ),
        SampleFormat::U16 => device.build_output_stream(
            &stream_cfg,
            move |data: &mut [u16], _| {
                render_output_frames(data, channels, out_rate, &shared, &mut reverb, |v| {
                    (((v.clamp(-1.0, 1.0) * 0.5) + 0.5) * u16::MAX as f32) as u16
                });
            },
            err_fn,
            None,
        ),
        other => {
            return Err(format!(
                "Formato de áudio de saída não suportado: {:?}",
                other
            ))
        }
    }
    .map_err(|e| format!("Falha ao abrir saída de áudio: {}", e))?;

    stream
        .play()
        .map_err(|e| format!("Falha ao iniciar reprodução de áudio: {}", e))?;
    Ok(stream)
}

fn render_output_frames<T, F>(
    data: &mut [T],
    channels: usize,
    out_rate: f64,
    shared: &SharedAudioState,
    reverb: &mut SimpleReverb,
    convert: F,
) where
    F: Fn(f32) -> T,
{
    let frames = data.len() / channels.max(1);
    let music_vol = f32::from_bits(shared.music_vol_bits.load(Ordering::Relaxed));
    let guide_vol = f32::from_bits(shared.guide_vol_bits.load(Ordering::Relaxed));
    let mic_vol = f32::from_bits(shared.mic_vol_bits.load(Ordering::Relaxed));
    let mic_muted = shared.mic_muted.load(Ordering::Relaxed);
    let use_reverb = shared.mic_reverb.load(Ordering::Relaxed);
    let mic_active = shared.mic_active.load(Ordering::Relaxed);
    let playing = shared.is_playing.load(Ordering::Relaxed);

    let stems_opt = if playing {
        shared.stems.try_lock().ok().and_then(|g| g.clone())
    } else {
        None
    };

    let gen_before = shared.generation.load(Ordering::Acquire);
    let mut cursor = shared.cursor();

    // Keep SPSC ring buffer tight for minimal live-mic latency (~40 ms ceiling), zero heap allocs
    if mic_active {
        shared.mic_ring.trim_to(frames.max(1024) * 3);
    }

    for f in 0..frames {
        let (inst_l, inst_r, voc_l, voc_r) = if let Some(ref stems) = stems_opt {
            let idx = cursor.floor() as usize;
            if idx < stems.inst_l.len() {
                let next = (idx + 1).min(stems.inst_l.len() - 1);
                let frac = (cursor - idx as f64) as f32;
                let il = stems.inst_l[idx] + (stems.inst_l[next] - stems.inst_l[idx]) * frac;
                let ir = stems.inst_r[idx] + (stems.inst_r[next] - stems.inst_r[idx]) * frac;
                let vl = stems.voc_l[idx] + (stems.voc_l[next] - stems.voc_l[idx]) * frac;
                let vr = stems.voc_r[idx] + (stems.voc_r[next] - stems.voc_r[idx]) * frac;
                cursor += stems.sample_rate as f64 / out_rate;
                (il, ir, vl, vr)
            } else {
                if shared.generation.load(Ordering::Acquire) == gen_before {
                    shared.is_playing.store(false, Ordering::Relaxed);
                    shared.finished.store(true, Ordering::Relaxed);
                }
                (0.0, 0.0, 0.0, 0.0)
            }
        } else {
            (0.0, 0.0, 0.0, 0.0)
        };

        let raw_mic = if mic_active {
            shared.mic_ring.pop().unwrap_or(0.0)
        } else {
            0.0
        };
        let proc_mic = if use_reverb && mic_active && !mic_muted {
            reverb.process(raw_mic)
        } else {
            raw_mic
        };

        let (out_l, out_r) = mix_frame(
            inst_l, inst_r, voc_l, voc_r, proc_mic, music_vol, guide_vol, mic_vol, mic_muted,
        );

        let base = f * channels;
        if channels == 1 {
            data[base] = convert((out_l + out_r) * 0.5);
        } else {
            data[base] = convert(out_l);
            data[base + 1] = convert(out_r);
            for c in 2..channels {
                data[base + c] = convert(0.0);
            }
        }
    }

    // Only commit cursor if no concurrent seek / stop / load_stems happened mid-callback
    if stems_opt.is_some() && shared.generation.load(Ordering::Acquire) == gen_before {
        shared.cursor_bits.store(cursor.to_bits(), Ordering::Release);
    }
}

fn start_input_stream(
    shared: Arc<SharedAudioState>,
    device_name: Option<&str>,
    output_rate: u32,
) -> Result<Stream, String> {
    let device = pick_input_device(device_name)?;
    let config: SupportedStreamConfig = device
        .default_input_config()
        .map_err(|e| format!("Falha ao ler configuração do microfone: {}", e))?;
    let sample_format = config.sample_format();
    let stream_cfg: cpal::StreamConfig = config.into();
    let channels = stream_cfg.channels.max(1) as usize;
    let in_rate = stream_cfg.sample_rate.0;
    let err_fn = |err| eprintln!("Erro no stream do microfone: {}", err);

    let mut resampler = MicResampler::new(in_rate, output_rate);

    let stream = match sample_format {
        SampleFormat::F32 => device.build_input_stream(
            &stream_cfg,
            move |data: &[f32], _| {
                for frame in data.chunks(channels) {
                    let sum: f32 = frame.iter().copied().sum();
                    resampler.push_sample(sum / channels as f32, |s| shared.mic_ring.push(s));
                }
            },
            err_fn,
            None,
        ),
        SampleFormat::I16 => device.build_input_stream(
            &stream_cfg,
            move |data: &[i16], _| {
                for frame in data.chunks(channels) {
                    let sum: f32 = frame.iter().map(|&s| s as f32 / 32768.0).sum();
                    resampler.push_sample(sum / channels as f32, |s| shared.mic_ring.push(s));
                }
            },
            err_fn,
            None,
        ),
        SampleFormat::U16 => device.build_input_stream(
            &stream_cfg,
            move |data: &[u16], _| {
                for frame in data.chunks(channels) {
                    let sum: f32 = frame
                        .iter()
                        .map(|&s| (s as f32 / 65535.0) * 2.0 - 1.0)
                        .sum();
                    resampler.push_sample(sum / channels as f32, |s| shared.mic_ring.push(s));
                }
            },
            err_fn,
            None,
        ),
        other => {
            return Err(format!(
                "Formato de entrada do microfone não suportado: {:?}",
                other
            ))
        }
    }
    .map_err(|e| format!("Falha ao abrir microfone: {}", e))?;

    stream
        .play()
        .map_err(|e| format!("Falha ao iniciar captura do microfone: {}", e))?;
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mix_frame_guide_vocal_zero_mutes_vocals() {
        let (l, r) = mix_frame(0.5, 0.5, 0.8, 0.8, 0.9, 1.0, 0.0, 1.0, true);
        assert!((l - 0.5).abs() < 1e-4, "expected ~0.5, got {}", l);
        assert!((r - 0.5).abs() < 1e-4, "expected ~0.5, got {}", r);
    }

    #[test]
    fn test_mix_frame_soft_clips_hot_sum() {
        let (l, r) = mix_frame(0.9, 0.9, 0.9, 0.9, 0.9, 1.0, 1.0, 1.0, false);
        assert!(l.is_finite() && r.is_finite());
        assert!(l > 0.0 && l <= 1.0);
        assert!(r > 0.0 && r <= 1.0);
    }

    #[test]
    fn test_simple_reverb_decays_without_exploding() {
        let mut rev = SimpleReverb::new(44100);
        let mut peak = 0.0f32;
        let first = rev.process(1.0);
        peak = peak.max(first.abs());
        let mut tail = 0.0f32;
        for i in 0..44100 {
            let y = rev.process(0.0);
            assert!(y.is_finite());
            peak = peak.max(y.abs());
            if i > 40000 {
                tail = tail.max(y.abs());
            }
        }
        assert!(peak < 1.5, "reverb peak exploded: {}", peak);
        assert!(tail < 1e-2, "reverb did not decay: {}", tail);
    }

    #[test]
    fn test_mic_resampler_converts_16khz_to_48khz_preserving_ratio() {
        let mut rs = MicResampler::new(16000, 48000);
        let input: Vec<f32> = (0..160).map(|i| i as f32 / 160.0).collect();
        let mut out = Vec::new();
        rs.push_block(&input, |s| out.push(s));
        assert!(
            (out.len() as isize - 477).abs() <= 6,
            "unexpected len {}",
            out.len()
        );
        assert!(out.iter().all(|s| s.is_finite()));
    }

    #[test]
    fn test_lock_free_ring_buffer_push_pop_and_drop_oldest_on_overflow() {
        let rb = SpscRing::new(8);
        for i in 0..10 {
            rb.push(i as f32);
        }
        let mut drained = Vec::new();
        while let Some(v) = rb.pop() {
            drained.push(v);
        }
        assert!(drained.len() <= 8);
        assert_eq!(*drained.last().unwrap(), 9.0);
    }
}
