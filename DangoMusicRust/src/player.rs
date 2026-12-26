//! 音频播放：持续的 rodio 解码队列 + 可重连的 CPAL 默认输出流。
//! 输出设备改变不重建 Sink，播放位置、暂停状态、音量及桌面歌词时钟均保留。

use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex, Weak};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rodio::cpal::{
    self,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use rodio::queue::SourcesQueueOutput;
use rodio::source::UniformSourceIterator;
use rodio::{Decoder, Sink, Source};

const PROBE_INTERVAL: Duration = Duration::from_millis(400);
const STALL_TIMEOUT: Duration = Duration::from_secs(2);

/// The queue is not owned by a particular output stream. A device can disappear
/// without dropping the decoder or changing the Sink's clock.
#[derive(Clone)]
struct SharedQueue(Arc<Mutex<SourcesQueueOutput<f32>>>);

impl Iterator for SharedQueue {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        self.0.lock().unwrap().next()
    }
}
impl Source for SharedQueue {
    fn current_frame_len(&self) -> Option<usize> {
        self.0.lock().unwrap().current_frame_len()
    }
    fn channels(&self) -> u16 {
        self.0.lock().unwrap().channels()
    }
    fn sample_rate(&self) -> u32 {
        self.0.lock().unwrap().sample_rate()
    }
    fn total_duration(&self) -> Option<Duration> {
        self.0.lock().unwrap().total_duration()
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        self.0.lock().unwrap().try_seek(pos)
    }
}

#[derive(Clone, Default)]
struct Bus(Arc<Mutex<Option<SharedQueue>>>);
impl Bus {
    fn current(&self) -> Option<SharedQueue> {
        self.0.lock().unwrap().clone()
    }
    fn set(&self, source: Option<SharedQueue>) {
        *self.0.lock().unwrap() = source;
    }
}

struct Output {
    device: cpal::Device,
    // Keep the OS stream alive for the duration of the route.
    _stream: cpal::Stream,
    failed: Arc<AtomicBool>,
    callbacks: Arc<AtomicU64>,
    last_callbacks: u64,
    last_activity: Instant,
}

impl Output {
    fn open(device: cpal::Device, bus: &Bus) -> Result<Self, String> {
        let config = device.default_output_config().map_err(|e| e.to_string())?;
        // WASAPI shared mode uses the selected endpoint's own mix format.
        // Never silently fall back to a different, non-default device.
        let failed = Arc::new(AtomicBool::new(false));
        let callbacks = Arc::new(AtomicU64::new(0));
        let stream_config = config.config();
        macro_rules! build {
            ($t:ty) => {
                build_stream::<$t>(&device, &stream_config, bus, &failed, &callbacks)
            };
        }
        let stream = match config.sample_format() {
            cpal::SampleFormat::F32 => build!(f32),
            cpal::SampleFormat::F64 => build!(f64),
            cpal::SampleFormat::I8 => build!(i8),
            cpal::SampleFormat::I16 => build!(i16),
            cpal::SampleFormat::I32 => build!(i32),
            cpal::SampleFormat::I64 => build!(i64),
            cpal::SampleFormat::U8 => build!(u8),
            cpal::SampleFormat::U16 => build!(u16),
            cpal::SampleFormat::U32 => build!(u32),
            cpal::SampleFormat::U64 => build!(u64),
            _ => return Err("不支持的音频输出格式".into()),
        }
        .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Self {
            device,
            _stream: stream,
            failed,
            callbacks,
            last_callbacks: 0,
            last_activity: Instant::now(),
        })
    }

    fn healthy(&mut self) -> bool {
        let now = self.callbacks.load(Ordering::Relaxed);
        if now != self.last_callbacks {
            self.last_callbacks = now;
            self.last_activity = Instant::now();
        }
        !self.failed.load(Ordering::Acquire) && self.last_activity.elapsed() < STALL_TIMEOUT
    }
}

fn build_stream<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    bus: &Bus,
    failed: &Arc<AtomicBool>,
    callbacks: &Arc<AtomicU64>,
) -> Result<cpal::Stream, cpal::BuildStreamError>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    let (channels, rate) = (config.channels, config.sample_rate.0);
    let bus = bus.clone();
    let failed_callback = Arc::clone(failed);
    let failed_data = Arc::clone(failed);
    let callbacks = Arc::clone(callbacks);
    let mut current: Option<(SharedQueue, UniformSourceIterator<SharedQueue, f32>)> = None;
    device.build_output_stream(
        config,
        move |samples: &mut [T], _| {
            callbacks.fetch_add(1, Ordering::Relaxed);
            if failed_data.load(Ordering::Acquire) {
                samples.fill(T::from_sample(0.0));
                return;
            }
            let Some(queue) = bus.current() else {
                current = None;
                samples.fill(T::from_sample(0.0));
                return;
            };
            if current
                .as_ref()
                .is_none_or(|(old, _)| !Arc::ptr_eq(&old.0, &queue.0))
            {
                let converted = UniformSourceIterator::new(queue.clone(), channels, rate);
                current = Some((queue, converted));
            }
            let (_, source) = current.as_mut().unwrap();
            for sample in samples.iter_mut() {
                *sample = T::from_sample(source.next().unwrap_or(0.0));
            }
        },
        move |err| {
            failed_callback.store(true, Ordering::Release);
            log::warn!("audio output stream failed: {err}");
        },
        None,
    )
}

/// On Windows CPAL's WASAPI equality compares the IMMDevice endpoint IDs, not
/// friendly names (which may collide, particularly for Bluetooth devices).
#[cfg(windows)]
fn same_device(a: &cpal::Device, b: &cpal::Device) -> bool {
    use cpal::platform::DeviceInner;
    match (a.as_inner(), b.as_inner()) {
        (DeviceInner::Wasapi(a), DeviceInner::Wasapi(b)) => a == b,
        #[allow(unreachable_patterns)]
        _ => false,
    }
}
#[cfg(not(windows))]
fn same_device(a: &cpal::Device, b: &cpal::Device) -> bool {
    a.name()
        .ok()
        .zip(b.name().ok())
        .is_some_and(|(a, b)| a == b)
}

#[derive(Default)]
struct RouteState {
    ready: bool,
    issue: Option<String>,
}

fn publish_route(state: &Mutex<RouteState>, result: Result<(), String>) {
    let (ready, issue) = match result {
        Ok(()) => (true, None),
        Err(e) => (false, Some(e)),
    };
    let mut state = state.lock().unwrap();
    if ready != state.ready || issue != state.issue {
        if let Some(e) = &issue {
            log::warn!("waiting for default audio output: {e}");
        } else {
            log::info!("default audio output connected");
        }
        state.ready = ready;
        state.issue = issue;
    }
}

// Runs even when the player has been minimized to the system tray.
fn output_worker(
    bus: Bus,
    state: Arc<Mutex<RouteState>>,
    wake: mpsc::Receiver<()>,
    started: mpsc::SyncSender<()>,
) {
    let host = cpal::default_host();
    let mut output: Option<Output> = None;
    let mut started = Some(started);
    loop {
        let default = host.default_output_device();
        let healthy = match (&default, &mut output) {
            (Some(device), Some(active)) => same_device(device, &active.device) && active.healthy(),
            _ => false,
        };
        if !healthy {
            // Stop the old consumer before opening the new one. While there is
            // no valid device, no one consumes samples, so the track clock stays put.
            output.take();
            match default {
                Some(device) => match Output::open(device, &bus) {
                    Ok(next) => {
                        log::info!(
                            "using default audio endpoint: {}",
                            next.device.name().unwrap_or_default()
                        );
                        output = Some(next);
                        publish_route(&state, Ok(()));
                    }
                    Err(e) => publish_route(&state, Err(e)),
                },
                None => publish_route(&state, Err("没有可用的默认音频输出设备".into())),
            }
        }
        if let Some(tx) = started.take() {
            let _ = tx.send(());
        }
        match wake.recv_timeout(PROBE_INTERVAL) {
            Ok(()) | Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

pub struct Player {
    bus: Bus,
    route: Arc<Mutex<RouteState>>,
    wake: Option<mpsc::Sender<()>>,
    worker: Option<JoinHandle<()>>,
    sink: Option<Arc<Sink>>,
    volume: f32,
    duration_ms: Option<u64>,
}

impl Player {
    pub fn new() -> Player {
        let bus = Bus::default();
        let route = Arc::new(Mutex::new(RouteState::default()));
        let (tx, rx) = mpsc::channel();
        let (started_tx, started_rx) = mpsc::sync_channel(1);
        let render_bus = bus.clone();
        let render_route = Arc::clone(&route);
        let worker = thread::Builder::new()
            .name("Dango-Audio-Route".into())
            .spawn(move || output_worker(render_bus, render_route, rx, started_tx))
            .ok();
        // Preserve the normal first-track/fixture behavior, without indefinitely
        // blocking the UI if Windows is still starting the audio service.
        if worker.is_some() {
            let _ = started_rx.recv_timeout(Duration::from_millis(1200));
        } else {
            publish_route(&route, Err("无法启动音频输出线程".into()));
        }
        Player {
            bus,
            route,
            wake: Some(tx),
            worker,
            sink: None,
            volume: 0.8,
            duration_ms: None,
        }
    }

    pub fn has_output(&self) -> bool {
        self.route.lock().unwrap().ready
    }

    pub fn output_issue(&self) -> Option<String> {
        let state = self.route.lock().unwrap();
        if state.ready {
            None
        } else {
            Some(
                state
                    .issue
                    .clone()
                    .unwrap_or_else(|| "正在连接默认音频设备".into()),
            )
        }
    }

    pub fn play_file(&mut self, path: &Path, volume: f32) -> Result<(), String> {
        let file = File::open(path).map_err(|e| format!("打开音频失败: {}", e))?;
        let source = Decoder::new(BufReader::new(file)).map_err(|e| format!("解码失败: {}", e))?;
        let duration = source
            .total_duration()
            .map(decoded_duration_ms)
            .filter(|&v| v > 0);
        let (sink, queue) = Sink::new_idle();
        sink.set_volume(volume);
        sink.append(source);
        self.stop();
        self.bus.set(Some(SharedQueue(Arc::new(Mutex::new(queue)))));
        self.sink = Some(Arc::new(sink));
        self.duration_ms = duration;
        self.volume = volume;
        // A song may be queued even before the endpoint is ready. Reconnecting
        // will start it at its current (initially zero) position.
        if let Some(wake) = &self.wake {
            let _ = wake.send(());
        }
        Ok(())
    }

    pub fn duration(&self) -> Option<u64> {
        self.duration_ms
    }

    pub fn stop(&mut self) {
        if let Some(s) = self.sink.take() {
            s.stop();
        }
        self.bus.set(None);
        self.duration_ms = None;
    }

    pub fn clock(&self) -> Option<Weak<Sink>> {
        self.sink.as_ref().map(Arc::downgrade)
    }

    pub fn active(&self) -> bool {
        self.sink.is_some()
    }

    pub fn is_paused(&self) -> bool {
        self.sink.as_ref().is_some_and(|s| s.is_paused())
    }

    pub fn toggle_pause(&self) {
        if let Some(sink) = &self.sink {
            if sink.is_paused() {
                sink.play();
            } else {
                sink.pause();
            }
        }
    }

    pub fn position_ms(&self) -> u64 {
        self.sink
            .as_ref()
            .map_or(0, |s| s.get_pos().as_millis() as u64)
    }

    pub fn seek(&self, ms: u64) -> Result<(), String> {
        let (Some(sink), Some(queue)) = (&self.sink, self.bus.current()) else {
            return Err("音频尚未就绪".into());
        };
        // Sink::try_seek waits for decoder feedback, normally from an output
        // callback. A device gap must not wait for another device to appear.
        // After a short normal wait, drive the *paused* queue locally just
        // until it handles the control. Scoped worker cannot leave a delayed
        // seek behind after this call returns.
        thread::scope(|scope| {
            let (tx, rx) = mpsc::sync_channel(1);
            scope.spawn(move || {
                let _ = tx.send(
                    sink.try_seek(Duration::from_millis(ms))
                        .map_err(|e| format!("无法跳转到该位置：{e}")),
                );
            });
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(result) => return result,
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err("音频跳转线程退出".into()),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            let paused = sink.is_paused();
            sink.pause();
            let result = loop {
                // Process one short block. Even when there is no OS stream
                // the periodic control wrapper still handles seek commands.
                {
                    let mut source = queue.0.lock().unwrap();
                    let channels = source.channels().max(1) as usize;
                    let frames = (source.sample_rate() as usize / 100).max(1);
                    for _ in 0..frames.saturating_mul(channels).clamp(64, 32768) {
                        let _ = source.next();
                    }
                }
                match rx.recv_timeout(Duration::from_millis(1)) {
                    Ok(result) => break result,
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        break Err("音频跳转线程退出".into())
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
            };
            if !paused {
                sink.play();
            }
            result
        })
    }

    pub fn set_volume(&mut self, v: f32) {
        self.volume = v;
        if let Some(s) = &self.sink {
            s.set_volume(v);
        }
    }

    pub fn volume(&self) -> f32 {
        self.volume
    }

    pub fn finished(&self) -> bool {
        self.sink.as_ref().map(|s| s.empty()).unwrap_or(false)
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop();
        // Disconnect the worker's notification channel. No device or process
        // beyond this player's own output is affected.
        self.wake.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

// rodio 0.20.1 的 Symphonia 后端在整秒时把 1/0 转成 u32::MAX 纳秒。
// 仅矫正这一精确的哨兵值，其他时长原样通过。
fn decoded_duration_ms(d: Duration) -> u64 {
    let overflow = Duration::from_nanos(u32::MAX as u64);
    let d = if d.subsec_nanos() == overflow.subsec_nanos() {
        d.saturating_sub(overflow)
    } else {
        d
    };
    d.as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_second_duration() {
        assert_eq!(decoded_duration_ms(Duration::new(60, u32::MAX)), 60000);
        assert_eq!(decoded_duration_ms(Duration::from_millis(60125)), 60125);
    }

    #[test]
    fn output_switch_keeps_sink_clock_and_controls() {
        let (sink, queue) = Sink::new_idle();
        let sink = Arc::new(sink);
        sink.set_volume(0.31);
        // Silence only; no OS audio stream or physical device changes.
        sink.append(
            rodio::source::Zero::<f32>::new(2, 48_000).take_duration(Duration::from_secs(20)),
        );
        let source = SharedQueue(Arc::new(Mutex::new(queue)));
        let clock = Arc::downgrade(&sink);
        {
            let mut first = UniformSourceIterator::<_, f32>::new(source.clone(), 2, 44_100);
            for _ in 0..44_100 {
                assert_eq!(first.next(), Some(0.0));
            }
        }
        let before = sink.get_pos();
        assert!(before >= Duration::from_millis(400), "{before:?}");
        assert!(!sink.empty());
        // No reader while the route is disconnected.
        thread::sleep(Duration::from_millis(30));
        assert_eq!(sink.get_pos(), before);
        sink.pause();
        let mut second = UniformSourceIterator::<_, f32>::new(source, 2, 48_000);
        for _ in 0..48_000 {
            assert_eq!(second.next(), Some(0.0));
        }
        assert!(sink.get_pos().abs_diff(before) < Duration::from_millis(25));
        assert!(sink.is_paused());
        assert_eq!(sink.volume(), 0.31);
        assert!(Arc::ptr_eq(&clock.upgrade().unwrap(), &sink));
        sink.play();
        for _ in 0..48_000 {
            let _ = second.next();
        }
        assert!(sink.get_pos() >= before + Duration::from_millis(400));
        assert!(!sink.empty());
    }

    #[test]
    fn seek_without_device_preserves_pause_and_current_track() {
        let (sink, queue) = Sink::new_idle();
        let sink = Arc::new(sink);
        sink.append(rodio::buffer::SamplesBuffer::new(
            2,
            48_000,
            vec![0f32; 48_000 * 2 * 8],
        ));
        sink.pause();
        let bus = Bus::default();
        bus.set(Some(SharedQueue(Arc::new(Mutex::new(queue)))));
        let player = Player {
            bus,
            route: Arc::new(Mutex::new(RouteState::default())),
            wake: None,
            worker: None,
            sink: Some(Arc::clone(&sink)),
            volume: 0.31,
            duration_ms: Some(8000),
        };
        assert!(!player.has_output());
        assert!(player.active() && !player.finished());
        player.seek(4000).unwrap();
        assert!(
            player.position_ms().abs_diff(4000) < 80,
            "{}",
            player.position_ms()
        );
        assert!(player.is_paused());
        assert!(player.active() && !player.finished());
    }
}
