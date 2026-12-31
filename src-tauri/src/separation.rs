use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ndarray::Array4;
use ort::execution_providers::directml::DirectMLExecutionProvider;
use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use ort::value::Tensor;
use rustfft::num_complex::Complex32;
use rustfft::FftPlanner;

use crate::paths::AppPaths;

static ORT_INITIALIZED: Mutex<bool> = Mutex::new(false);

#[cfg(windows)]
fn register_tools_dll_directory(dir: &Path) {
    use std::os::windows::ffi::OsStrExt;
    extern "system" {
        fn SetDllDirectoryW(lpPathName: *const u16) -> i32;
    }
    let wide: Vec<u16> = dir
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let _ = SetDllDirectoryW(wide.as_ptr());
    }
}

#[cfg(not(windows))]
fn register_tools_dll_directory(_dir: &Path) {}

#[derive(Debug, Clone)]
pub struct MdxConfig {
    pub n_fft: usize,
    pub hop_length: usize,
    pub dim_f: usize,
    pub dim_t: usize,
    pub compensate: f32,
    pub sample_rate: u32,
}

impl Default for MdxConfig {
    fn default() -> Self {
        Self {
            n_fft: 6144,
            hop_length: 1024,
            dim_f: 3072,
            dim_t: 256,
            compensate: 1.022,
            sample_rate: 44100,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct SeparationControl {
    pub cancel: Arc<AtomicBool>,
    pub pause: Arc<AtomicBool>,
}

impl SeparationControl {
    pub fn check_pause_or_cancel(&self) -> Result<(), SeparationError> {
        loop {
            if self.cancel.load(Ordering::SeqCst) {
                return Err(SeparationError::Cancelled);
            }
            if !self.pause.load(Ordering::SeqCst) {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SeparationError {
    #[error("Separação cancelada.")]
    Cancelled,
    #[error("Modelo MDX-Net ou ONNX Runtime não encontrado.")]
    ModelMissing,
    #[error("Erro na separação vocal: {0}")]
    Failed(String),
}

pub trait MdxChunkRunner {
    fn run_chunk(&mut self, input: Array4<f32>) -> Result<Array4<f32>, SeparationError>;
}

fn periodic_hann_window(n: usize) -> Vec<f32> {
    let n_f = n as f32;
    (0..n)
        .map(|i| 0.5 * (1.0 - (2.0 * std::f32::consts::PI * i as f32 / n_f).cos()))
        .collect()
}

fn stft_chunk(
    left: &[f32],
    right: &[f32],
    cfg: &MdxConfig,
    window: &[f32],
    planner: &mut FftPlanner<f32>,
) -> Array4<f32> {
    let n_fft = cfg.n_fft;
    let hop = cfg.hop_length;
    let dim_f = cfg.dim_f;
    let dim_t = cfg.dim_t;
    let pad = n_fft / 2;
    let chunk_len = left.len();

    let fft = planner.plan_fft_forward(n_fft);
    let mut tensor = Array4::<f32>::zeros((1, 4, dim_f, dim_t));
    let mut buf_l = vec![Complex32::new(0.0, 0.0); n_fft];
    let mut buf_r = vec![Complex32::new(0.0, 0.0); n_fft];

    for t in 0..dim_t {
        let start_signed = (t * hop) as isize - pad as isize;
        for i in 0..n_fft {
            let idx = start_signed + i as isize;
            let (sl, sr) = if idx >= 0 && (idx as usize) < chunk_len {
                (left[idx as usize], right[idx as usize])
            } else {
                (0.0, 0.0)
            };
            let w = window[i];
            buf_l[i] = Complex32::new(sl * w, 0.0);
            buf_r[i] = Complex32::new(sr * w, 0.0);
        }
        fft.process(&mut buf_l);
        fft.process(&mut buf_r);

        for f in 0..dim_f {
            tensor[[0, 0, f, t]] = buf_l[f].re;
            tensor[[0, 1, f, t]] = buf_l[f].im;
            tensor[[0, 2, f, t]] = buf_r[f].re;
            tensor[[0, 3, f, t]] = buf_r[f].im;
        }
    }

    tensor
}

fn istft_chunk(
    spec: &Array4<f32>,
    chunk_len: usize,
    cfg: &MdxConfig,
    window: &[f32],
    planner: &mut FftPlanner<f32>,
) -> (Vec<f32>, Vec<f32>) {
    let n_fft = cfg.n_fft;
    let hop = cfg.hop_length;
    let dim_f = cfg.dim_f;
    let dim_t = cfg.dim_t;
    let pad = n_fft / 2;
    let padded_len = chunk_len + n_fft;

    let ifft = planner.plan_fft_inverse(n_fft);
    let inv_n = 1.0 / n_fft as f32;

    let mut out_l = vec![0.0f32; padded_len];
    let mut out_r = vec![0.0f32; padded_len];
    let mut win_sq = vec![0.0f32; padded_len];
    let mut buf_l = vec![Complex32::new(0.0, 0.0); n_fft];
    let mut buf_r = vec![Complex32::new(0.0, 0.0); n_fft];

    for t in 0..dim_t {
        buf_l.fill(Complex32::new(0.0, 0.0));
        buf_r.fill(Complex32::new(0.0, 0.0));

        // DC component (f = 0)
        buf_l[0] = Complex32::new(spec[[0, 0, 0, t]], 0.0);
        buf_r[0] = Complex32::new(spec[[0, 2, 0, t]], 0.0);

        // Positive frequencies 1..dim_f and their conjugate mirrors
        let max_f = dim_f.min(n_fft / 2);
        for f in 1..max_f {
            let cl = Complex32::new(spec[[0, 0, f, t]], spec[[0, 1, f, t]]);
            let cr = Complex32::new(spec[[0, 2, f, t]], spec[[0, 3, f, t]]);
            buf_l[f] = cl;
            buf_l[n_fft - f] = cl.conj();
            buf_r[f] = cr;
            buf_r[n_fft - f] = cr.conj();
        }

        ifft.process(&mut buf_l);
        ifft.process(&mut buf_r);

        let offset = t * hop;
        for i in 0..n_fft {
            let pos = offset + i;
            if pos < padded_len {
                let w = window[i];
                out_l[pos] += buf_l[i].re * inv_n * w;
                out_r[pos] += buf_r[i].re * inv_n * w;
                win_sq[pos] += w * w;
            }
        }
    }

    let mut res_l = vec![0.0f32; chunk_len];
    let mut res_r = vec![0.0f32; chunk_len];
    for i in 0..chunk_len {
        let denom = win_sq[pad + i];
        if denom > 1e-8 {
            res_l[i] = out_l[pad + i] / denom;
            res_r[i] = out_r[pad + i] / denom;
        }
    }
    (res_l, res_r)
}

fn read_stereo_wav(path: &Path) -> Result<(Vec<f32>, Vec<f32>, u32), SeparationError> {
    let mut reader = hound::WavReader::open(path)
        .map_err(|e| SeparationError::Failed(format!("Falha ao abrir WAV {:?}: {}", path, e)))?;
    let spec = reader.spec();
    let samples: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Int => {
            let scale = (1u64 << (spec.bits_per_sample - 1)) as f32;
            reader
                .samples::<i32>()
                .map(|s| s.map(|v| v as f32 / scale))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| SeparationError::Failed(format!("Erro ao ler amostras WAV: {}", e)))?
        }
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| SeparationError::Failed(format!("Erro ao ler amostras float: {}", e)))?,
    };

    let (left, right) = if spec.channels == 1 {
        (samples.clone(), samples)
    } else {
        let ch = spec.channels as usize;
        let frames = samples.len() / ch;
        let mut l = Vec::with_capacity(frames);
        let mut r = Vec::with_capacity(frames);
        for f in 0..frames {
            l.push(samples[f * ch]);
            r.push(samples[f * ch + 1]);
        }
        (l, r)
    };

    Ok((left, right, spec.sample_rate))
}

fn write_stereo_wav(
    path: &Path,
    left: &[f32],
    right: &[f32],
    sample_rate: u32,
) -> Result<(), SeparationError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| SeparationError::Failed(e.to_string()))?;
    }
    let tmp = path.with_extension("wav.part");
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(&tmp, spec)
        .map_err(|e| SeparationError::Failed(format!("Falha ao criar WAV {:?}: {}", tmp, e)))?;

    for (&l, &r) in left.iter().zip(right.iter()) {
        let lc = if l.is_finite() {
            l.clamp(-1.0, 1.0)
        } else {
            0.0
        };
        let rc = if r.is_finite() {
            r.clamp(-1.0, 1.0)
        } else {
            0.0
        };
        writer
            .write_sample((lc * 32767.0).round() as i16)
            .map_err(|e| SeparationError::Failed(e.to_string()))?;
        writer
            .write_sample((rc * 32767.0).round() as i16)
            .map_err(|e| SeparationError::Failed(e.to_string()))?;
    }
    writer
        .finalize()
        .map_err(|e| SeparationError::Failed(e.to_string()))?;

    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        SeparationError::Failed(e.to_string())
    })?;
    Ok(())
}

pub fn separate_vocals_with_engine<E, F>(
    input_wav: &Path,
    instrumental_out: &Path,
    vocals_out: &Path,
    cfg: &MdxConfig,
    control: &SeparationControl,
    on_progress: F,
    engine: &mut E,
) -> Result<(), SeparationError>
where
    E: MdxChunkRunner,
    F: Fn(f32),
{
    control.check_pause_or_cancel()?;
    let (mix_l, mix_r, sample_rate) = read_stereo_wav(input_wav)?;
    let n_samples = mix_l.len();

    if n_samples == 0 {
        write_stereo_wav(instrumental_out, &[], &[], sample_rate)?;
        write_stereo_wav(vocals_out, &[], &[], sample_rate)?;
        on_progress(1.0);
        return Ok(());
    }

    let chunk_size = cfg.hop_length * (cfg.dim_t - 1);
    let trim = cfg.n_fft / 2;
    let gen_size = chunk_size.saturating_sub(2 * trim).max(cfg.hop_length);

    // Pad full mix on both sides by `trim` and trailing pad to cover final chunk
    let pad_right = trim + gen_size;
    let mut padded_l = vec![0.0f32; trim + n_samples + pad_right];
    let mut padded_r = vec![0.0f32; trim + n_samples + pad_right];
    padded_l[trim..trim + n_samples].copy_from_slice(&mix_l);
    padded_r[trim..trim + n_samples].copy_from_slice(&mix_r);

    let total_chunks = n_samples.div_ceil(gen_size).max(1);
    let window = periodic_hann_window(cfg.n_fft);
    let mut planner = FftPlanner::<f32>::new();

    let mut inst_l = vec![0.0f32; n_samples];
    let mut inst_r = vec![0.0f32; n_samples];

    for chunk_idx in 0..total_chunks {
        control.check_pause_or_cancel()?;

        let start = chunk_idx * gen_size;
        let slice_l = &padded_l[start..start + chunk_size];
        let slice_r = &padded_r[start..start + chunk_size];

        let input_spec = stft_chunk(slice_l, slice_r, cfg, &window, &mut planner);
        let output_spec = engine.run_chunk(input_spec)?;
        let (chunk_l, chunk_r) = istft_chunk(&output_spec, chunk_size, cfg, &window, &mut planner);

        let valid_start = trim;
        let out_offset = chunk_idx * gen_size;
        let copy_len = gen_size.min(n_samples.saturating_sub(out_offset));
        for i in 0..copy_len {
            inst_l[out_offset + i] = chunk_l[valid_start + i] * cfg.compensate;
            inst_r[out_offset + i] = chunk_r[valid_start + i] * cfg.compensate;
        }

        on_progress(((chunk_idx + 1) as f32 / total_chunks as f32).min(0.99));
    }

    control.check_pause_or_cancel()?;

    let mut voc_l = Vec::with_capacity(n_samples);
    let mut voc_r = Vec::with_capacity(n_samples);
    for i in 0..n_samples {
        voc_l.push((mix_l[i] - inst_l[i]).clamp(-1.0, 1.0));
        voc_r.push((mix_r[i] - inst_r[i]).clamp(-1.0, 1.0));
    }

    write_stereo_wav(instrumental_out, &inst_l, &inst_r, sample_rate)?;
    write_stereo_wav(vocals_out, &voc_l, &voc_r, sample_rate)?;
    on_progress(1.0);
    Ok(())
}

struct OrtMdxRunner {
    session: Session,
    input_name: String,
    model_path: std::path::PathBuf,
    using_directml: bool,
}

impl OrtMdxRunner {
    fn new(model_path: &Path, use_directml: bool) -> Result<Self, SeparationError> {
        let (session, using_directml) = if use_directml {
            match Self::build_session(model_path, true) {
                Ok(s) => (s, true),
                Err(_) => (Self::build_session(model_path, false)?, false),
            }
        } else {
            (Self::build_session(model_path, false)?, false)
        };

        let input_name = session
            .inputs
            .first()
            .map(|i| i.name.clone())
            .unwrap_or_else(|| "input".to_string());

        Ok(Self {
            session,
            input_name,
            model_path: model_path.to_path_buf(),
            using_directml,
        })
    }

    fn build_session(model_path: &Path, with_directml: bool) -> Result<Session, SeparationError> {
        let threads = std::thread::available_parallelism()
            .map(|n| n.get().saturating_sub(1).max(1))
            .unwrap_or(2);
        let mut builder = Session::builder()
            .map_err(|e| SeparationError::Failed(e.to_string()))?
            .with_optimization_level(GraphOptimizationLevel::Level3)
            .map_err(|e| SeparationError::Failed(e.to_string()))?
            .with_intra_threads(threads)
            .map_err(|e| SeparationError::Failed(e.to_string()))?;

        if with_directml {
            builder = builder
                .with_execution_providers([
                    DirectMLExecutionProvider::default().build().error_on_failure()
                ])
                .map_err(|e| SeparationError::Failed(e.to_string()))?;
        }

        builder
            .commit_from_file(model_path)
            .map_err(|e| SeparationError::Failed(format!("Erro ao carregar modelo ONNX: {}", e)))
    }

    fn infer(&mut self, input: &Array4<f32>) -> Result<Array4<f32>, SeparationError> {
        let tensor = Tensor::from_array(input.clone())
            .map_err(|e| SeparationError::Failed(format!("Falha ao criar tensor ONNX: {}", e)))?;
        let outputs = self
            .session
            .run(ort::inputs![self.input_name.as_str() => tensor])
            .map_err(|e| SeparationError::Failed(format!("Falha na inferência ONNX: {}", e)))?;

        let extracted = outputs[0]
            .try_extract_array::<f32>()
            .map_err(|e| SeparationError::Failed(format!("Saída ONNX inválida: {}", e)))?;
        let owned = extracted
            .into_dimensionality::<ndarray::Ix4>()
            .map_err(|e| SeparationError::Failed(format!("Shape ONNX inesperado: {}", e)))?
            .to_owned();
        Ok(owned)
    }
}

impl MdxChunkRunner for OrtMdxRunner {
    fn run_chunk(&mut self, input: Array4<f32>) -> Result<Array4<f32>, SeparationError> {
        match self.infer(&input) {
            Ok(out) => Ok(out),
            Err(_err) if self.using_directml => {
                // Automatic safe fallback to CPU if an older iGPU DirectML driver fails mid-inference
                self.session = Self::build_session(&self.model_path, false)?;
                self.using_directml = false;
                self.infer(&input)
            }
            Err(err) => Err(err),
        }
    }
}

fn ensure_ort_initialized(paths: &AppPaths) -> Result<(), SeparationError> {
    let dll = paths.onnxruntime_dll_path();
    if !dll.exists() {
        return Err(SeparationError::ModelMissing);
    }
    let mut initialized = ORT_INITIALIZED
        .lock()
        .map_err(|_| SeparationError::Failed("Lock ONNX Runtime corrompido.".into()))?;
    if *initialized {
        return Ok(());
    }
    // Ensure Windows resolves companion DLLs (DirectML.dll, onnxruntime_providers_shared.dll) in tools/
    register_tools_dll_directory(&paths.tools_dir());
    ort::init_from(dll.to_string_lossy().to_string())
        .commit()
        .map_err(|e| SeparationError::Failed(format!("Falha ao inicializar ONNX Runtime: {}", e)))?;
    *initialized = true;
    Ok(())
}

pub fn separate_vocals<F>(
    paths: &AppPaths,
    input_wav: &Path,
    instrumental_out: &Path,
    vocals_out: &Path,
    use_directml: bool,
    control: &SeparationControl,
    on_progress: F,
) -> Result<bool, SeparationError>
where
    F: Fn(f32),
{
    let model_path = paths.mdx_model_path();
    if !model_path.exists() {
        return Err(SeparationError::ModelMissing);
    }
    ensure_ort_initialized(paths)?;

    let mut runner = OrtMdxRunner::new(&model_path, use_directml)?;
    let cfg = MdxConfig::default();
    separate_vocals_with_engine(
        input_wav,
        instrumental_out,
        vocals_out,
        &cfg,
        control,
        on_progress,
        &mut runner,
    )?;
    Ok(runner.using_directml)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    struct IdentityRunner;
    impl MdxChunkRunner for IdentityRunner {
        fn run_chunk(&mut self, input: Array4<f32>) -> Result<Array4<f32>, SeparationError> {
            Ok(input)
        }
    }

    struct CancellingRunner {
        control: SeparationControl,
    }
    impl MdxChunkRunner for CancellingRunner {
        fn run_chunk(&mut self, input: Array4<f32>) -> Result<Array4<f32>, SeparationError> {
            self.control.cancel.store(true, Ordering::SeqCst);
            Ok(input)
        }
    }

    fn write_test_wav(path: &Path, samples_lr: &[(f32, f32)], sample_rate: u32) {
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(path, spec).unwrap();
        for &(l, r) in samples_lr {
            writer.write_sample((l * 32767.0) as i16).unwrap();
            writer.write_sample((r * 32767.0) as i16).unwrap();
        }
        writer.finalize().unwrap();
    }

    fn read_test_wav(path: &Path) -> Vec<(f32, f32)> {
        let mut reader = hound::WavReader::open(path).unwrap();
        let samples: Vec<f32> = reader
            .samples::<i16>()
            .map(|s| s.unwrap() as f32 / 32768.0)
            .collect();
        samples.chunks_exact(2).map(|c| (c[0], c[1])).collect()
    }

    #[test]
    fn test_stft_istft_identity_reconstructs_stereo_signal() {
        let dir = tempdir().unwrap();
        let input = dir.path().join("in.wav");
        let inst = dir.path().join("inst.wav");
        let voc = dir.path().join("voc.wav");

        // 1.5s stereo sine (non-multiple of hop_length, shorter than 1 dim_t=256 chunk)
        let n = 66153usize;
        let samples: Vec<(f32, f32)> = (0..n)
            .map(|i| {
                let t = i as f32 / 44100.0;
                (
                    (2.0 * std::f32::consts::PI * 440.0 * t).sin() * 0.4,
                    (2.0 * std::f32::consts::PI * 660.0 * t).sin() * 0.3,
                )
            })
            .collect();
        write_test_wav(&input, &samples, 44100);

        let mut cfg = MdxConfig::default();
        cfg.compensate = 1.0;
        let control = SeparationControl::default();
        let mut runner = IdentityRunner;

        separate_vocals_with_engine(&input, &inst, &voc, &cfg, &control, |_| {}, &mut runner)
            .unwrap();

        let inst_out = read_test_wav(&inst);
        let voc_out = read_test_wav(&voc);
        assert_eq!(inst_out.len(), n);
        assert_eq!(voc_out.len(), n);

        let mut err_sq = 0.0f64;
        let mut voc_sq = 0.0f64;
        let start = 2048;
        let end = n - 2048;
        for i in start..end {
            assert!(inst_out[i].0.is_finite() && inst_out[i].1.is_finite());
            assert!(voc_out[i].0.is_finite() && voc_out[i].1.is_finite());
            let dl = (inst_out[i].0 - samples[i].0) as f64;
            let dr = (inst_out[i].1 - samples[i].1) as f64;
            err_sq += dl * dl + dr * dr;
            voc_sq += (voc_out[i].0 as f64).powi(2) + (voc_out[i].1 as f64).powi(2);
        }
        let rms_err = (err_sq / (2 * (end - start)) as f64).sqrt();
        let rms_voc = (voc_sq / (2 * (end - start)) as f64).sqrt();
        assert!(rms_err < 2e-3, "rms_err too large: {}", rms_err);
        assert!(rms_voc < 2e-3, "rms_voc too large: {}", rms_voc);
    }

    #[test]
    fn test_separation_handles_silence_without_nan() {
        let dir = tempdir().unwrap();
        let input = dir.path().join("silent.wav");
        let inst = dir.path().join("inst.wav");
        let voc = dir.path().join("voc.wav");

        write_test_wav(&input, &vec![(0.0, 0.0); 12000], 44100);
        let control = SeparationControl::default();
        let mut runner = IdentityRunner;

        separate_vocals_with_engine(
            &input,
            &inst,
            &voc,
            &MdxConfig::default(),
            &control,
            |_| {},
            &mut runner,
        )
        .unwrap();

        let inst_out = read_test_wav(&inst);
        assert_eq!(inst_out.len(), 12000);
        assert!(inst_out.iter().all(|&(l, r)| l == 0.0 && r == 0.0));
    }

    #[test]
    fn test_separation_honors_cancel_flag_between_chunks() {
        let dir = tempdir().unwrap();
        let input = dir.path().join("long.wav");
        let inst = dir.path().join("inst.wav");
        let voc = dir.path().join("voc.wav");

        write_test_wav(&input, &vec![(0.1, -0.1); 300_000], 44100);
        let control = SeparationControl::default();
        let mut runner = CancellingRunner {
            control: control.clone(),
        };

        let res = separate_vocals_with_engine(
            &input,
            &inst,
            &voc,
            &MdxConfig::default(),
            &control,
            |_| {},
            &mut runner,
        );
        assert_eq!(res, Err(SeparationError::Cancelled));
        assert!(!inst.exists());
        assert!(!voc.exists());
    }

    #[test]
    fn test_separation_honors_pause_and_resumes() {
        let dir = tempdir().unwrap();
        let input = dir.path().join("short.wav");
        let inst = dir.path().join("inst.wav");
        let voc = dir.path().join("voc.wav");

        write_test_wav(&input, &vec![(0.05, 0.05); 8000], 44100);
        let control = SeparationControl::default();
        control.pause.store(true, Ordering::SeqCst);

        let control_clone = control.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            control_clone.pause.store(false, Ordering::SeqCst);
        });

        let mut runner = IdentityRunner;
        separate_vocals_with_engine(
            &input,
            &inst,
            &voc,
            &MdxConfig::default(),
            &control,
            |_| {},
            &mut runner,
        )
        .unwrap();
        assert!(inst.exists());
    }
}
