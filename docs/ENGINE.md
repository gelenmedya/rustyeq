# The rustyeq engine

rustyeq's own audio engine, written from scratch in Rust, in place of Equalizer APO. Like Equalizer APO it is an Audio
Processing Object (APO): a COM DLL that Windows' audio engine (`audiodg.exe`) loads for an output device and runs on
everything that device plays, inside Windows' own audio path, so it adds no latency. Equalizer APO stays supported: the
app can write for either engine.

What it does better than Equalizer APO 1.4.2:

- A change of tone is crossfaded over 10 ms between the old and the new filters, handed over without a lock or an
  allocation on the audio thread (Equalizer APO swaps plain pointers and allocates with `malloc` around it).
- 64-bit filter state, transposed direct form II, denormals flushed, every channel's cascade run together.
- `Matched` filter design (Vicanek) that keeps peaks and shelves near Nyquist the shape they were drawn.
- Every exported function and COM method is guarded: a panic turns the engine into a pass-through, it never takes the
  system's sound down with it.
- It says what it is doing: one status file per device (rate, channels, the tone it plays), so the app can show whether the
  tone is really heard.

## The parts

| Crate | What it is |
|---|---|
| `eq-dsp` | The sound path, no Windows: the tone file format (`program`), filter design (`design`), the real-time engine (`engine`). |
| `eq-setup` | Where the engine lives (`layout`: COM id, folders, registry keys) and installing it on devices (`install`, administrator). |
| `eq-apo` | The DLL (`rustyeq_apo.dll`): COM class, format negotiation, the audio-thread entry, the tone watcher, the status file. |
| `eq-core`, `eq-app` | Turn a tone into a `Program` (`eq_core::engine`), write `tone.txt`, run the installer elevated (`rustyeq.exe --engine install\|uninstall {endpoint-guid}`), read the status files. |

Build the DLL with `cargo build -p eq-apo --profile engine`: the workspace's release profile aborts on a panic, and inside
audiodg that would take every sound on the PC down; the `engine` profile unwinds, so the guards can catch it.

Measured (release, this machine, 480-frame buffers): 39 ns a frame for 2 channels and 10 filters, 326 ns for 8 channels
and 32 filters (1.6 % of the buffer's time); double that while a crossfade runs. The DLL is about 420 KB with no
dependency beyond Windows' own system DLLs.

## The tone file

`%ProgramData%\rustyeq\engine\tone.txt`, ASCII, written whole by the app (to a temporary name, then renamed over the old
one). The engine reads it on a thread of its own when the folder changes.

```
rustyeq-engine 1
mode normal
preamp -7.25
design cookbook
pre PK 60 4 1.2
main HP 35 0 0.7071
main LS 75 6 0.71
side PK 450 6 0.8
```

- Line 1 is exactly `rustyeq-engine 1`. Blank lines and lines starting with `#` are skipped. Line ends LF or CRLF.
- `mode normal|bypass|delta|flat`, `preamp <dB>`, `design cookbook|matched`: each at most once; missing means `normal`,
  `0`, `cookbook`. A preamp above 0 is clamped to 0.
- `pre|main|side <kind> <Hz> <dB> <Q>`, in order, kinds `PK LS HS HP LP`. Numbers use a point, may be negative, have an
  exponent-free decimal form. Frequency above 0, Q above 0, all finite, else the line is an error. At most 64 per list.
- Anything else is an error, and the engine keeps playing the program it had.

## Filter design

`Coeffs::design(stage, fs, design)`, normalized so a0 = 1.

- `Cookbook`: the RBJ audio-EQ cookbook, the same formulas as `eq-core::filter::Biquad::new` (a shelf's frequency is its
  midpoint, a peak's its centre, a pass's its corner; `A = 10^(dB/40)`, `alpha = sin(w)/(2Q)`, shelves with
  `2 sqrt(A) alpha`). Must agree with eq-core to 1e-9 so the curve the app draws is the sound that is heard.
- `Matched`: Martin Vicanek, "Matched Second Order Digital Filters" (2016): peak, low and high shelf, high-pass and
  low-pass matched to the analog prototype's magnitude at DC, at the centre and at Nyquist (the paper covers the peak and
  the passes; the shelves use the same recipe on RBJ's analog shelves). Where the closed form still strays more than 0.1
  dB (a wide peak or a shelf near Nyquist), the pole pair is polished by a small bounded search on the control thread.
  Below fs/8 peaks and shelves agree with `Cookbook` within 0.1 dB; at 16 kHz at 44.1 kHz a +6 dB peak of Q 1 stays within
  0.5 dB of the analog response (0.3 dB measured).
- A frequency at or above 0.499 fs: peaks and shelves become identity (a high shelf above Nyquist would otherwise do
  nothing audible anyway), a high-pass becomes identity, a low-pass becomes identity. Non-finite input: identity.

## The engine

`engine(rate, channels, lfe, max_frames) -> (Engine, Control)`.

- Order per frame: preamp on every channel (LFE included); then `pre` then `main` on every channel except the LFE; then,
  if there are at least two channels and neither channel 0 nor 1 is the LFE, mid = (L+R)/2, side = (L-R)/2 of channels 0 and 1, `side` filters on the side
  signal, L = mid+side, R = mid-side. Mono: `side` is skipped.
- `Bypass`: the preamp only. `Flat`: nothing, the buffer is left bit-identical. `Delta`: output = (preamp, then
  filters) minus (preamp alone), with the filters' state kept running.
- Processing in f64 internally, state in transposed direct form II. Flush denormals: set FTZ/DAZ (x86-64 MXCSR bits 15
  and 6; aarch64 FPCR.FZ) on entry to `process` and restore the caller's value on exit.
- Handover: `Control::set` designs the coefficients (allocating, on its own thread) and publishes them through one atomic
  pointer slot. `Engine::process` takes what is in the slot at the start of a call (a swap, never a wait), and keeps the
  old set running beside the new one for `round(rate * 0.010)` frames, mixing them with a raised-cosine fade whose two
  weights sum to 1 (correlated signals stay at one loudness). The new set starts with the old set's state copied when
  the stage lists have the same shape, and from zero otherwise. The set it is done with goes back to `Control` through
  a second slot and is freed in `Control::collect`. A `set` during a running fade: the fade completes into the newest.
- `process` must not allocate, free, lock, block or call the operating system; tests check it with a counting global
  allocator. It accepts any frame count from 0 to `max_frames`; more frames than `max_frames` are processed in pieces.
- Each `Engine` and `Control` is `Send`. Dropping either side is safe whatever the other is doing.

## The DLL (`eq-apo`)

- One COM class, `layout::APO_CLSID`, implementing `IAudioProcessingObject`, `IAudioProcessingObjectRT`,
  `IAudioProcessingObjectConfiguration` and `IAudioSystemEffects` (also `IAudioSystemEffects2` when asked; not
  `IAudioProcessingObjectVBR`). Exports `DllGetClassObject`, `DllCanUnloadNow`, `DllRegisterServer`,
  `DllUnregisterServer` (the last two write and remove only the COM and AudioEngine registration, not any device).
- `GetRegistrationProperties`: flags `APO_FLAG_INPLACE | APO_FLAG_FRAMESPERSECOND_MUST_MATCH |
  APO_FLAG_BITSPERSAMPLE_MUST_MATCH | APO_FLAG_SAMPLESPERFRAME_MUST_MATCH`, 1 input, 1 output, unlimited instances,
  interface `IAudioProcessingObject`, allocated with `CoTaskMemAlloc`.
- `Initialize`: accepts `APOInitBaseStruct` alone (tests), `APOInitSystemEffects`, `2` or `3` by `cbSize`; from the
  endpoint's property store reads `PKEY_AudioEndpoint_GUID`. With a device GUID, reads `Chain` under
  `layout::device_key(guid)` and, if set, creates that COM class in-process and initializes it with the same struct (the
  device's own effect, run first). A chain that fails to load is left out and noted in the status file.
- Formats: float32 (`KSDATAFORMAT_SUBTYPE_IEEE_FLOAT`, 32 bits) only, any rate, 1 to 32 channels, the same in and
  out; anything else is answered `S_FALSE` with the float32 format of the same rate and channels as the suggestion, or
  `APOERR_FORMAT_NOT_SUPPORTED`. The chain is asked first when there is one.
- `LockForProcess`: builds the `Engine` for the format (LFE index from the channel mask when it is a WAVEFORMATEXTENSIBLE,
  else none) and starts the watcher thread, which loads `tone.txt` immediately and then waits on a change notification
  of its folder (plus a 2 s timeout as a safety net), debounced 20 ms, and calls `Control::set`. `UnlockForProcess`
  stops the thread (an event) and drops the engine.
- `APOProcess`: runs the chain first if any (in place), then the engine in place on the output buffer;
  `BUFFER_SILENT` input is passed on silent without running the filters unless a fade or delta is running (the filters'
  memory is cleared once at the start of such silence, so an old tail does not sound when the sound comes back); sets
  `u32ValidFrameCount` and `u32BufferFlags`. No allocation, lock or system call.
- `GetLatency`: 0 plus the chain's.
- Every exported function and COM method runs inside `catch_unwind`; on a panic the instance turns into a pass-through
  (copies input to output) and returns `E_FAIL` from non-real-time methods.
- Status file `layout::status_dir()\{endpoint-guid}.txt`, written by the watcher thread (never the audio thread) when
  processing starts, when a tone is applied or refused, and when it stops:

  ```
  rustyeq-engine-status 1
  version 0.3.0
  state running|stopped
  rate 48000
  channels 2
  chain {CLSID}|none|failed
  tone ok <length in bytes of the tone.txt applied>|error <line>|missing
  ```

## Installing (`eq-setup`, administrator)

`install(endpoint_guid, slot, dll_source)` and `uninstall(endpoint_guid)`, plus `status()` that needs no rights.

1. Copies the DLL to `layout::dll_root()\<version>\rustyeq_apo.dll` (an older version folder stays while audiodg holds it,
   and is deleted at the next install when it can be), registers the COM class (`InprocServer32`, `ThreadingModel`
   `Both`) and the `AudioEngine\AudioProcessingObjects\{APO_CLSID}` record under HKLM\SOFTWARE\Classes, and sets
   `DisableProtectedAudioDG = 1` (as Equalizer APO does).
2. Creates `layout::data_dir()` and `status_dir()`, giving `LOCAL SERVICE` read and write and the interactive users
   modify on the data dir.
3. For the device: opens its `FxProperties`; if it cannot be written, takes ownership for Administrators
   (`SeTakeOwnershipPrivilege`) and adds full control for Administrators to its ACL, as Equalizer APO's configurator does.
   Records under `layout::device_key(guid)`: `Slot`, `Original` (what was in the slot) and `Chain` (what the engine should
   run first: `Original`, unless `Original` is one of Equalizer APO's CLSIDs, then the matching child CLSID Equalizer APO
   recorded under its `Child APOs\{guid}` key, `PostMixChild` or the slot's own value there, or "" for none). Writes
   `APO_CLSID` into the slot, sets the slot's mode list to `DEFAULT_MODE` if it has none, and deletes `DISABLE_SYSFX`.
   The slot is `SLOT_EFX` by default, `SLOT_MFX` when asked (Bluetooth combines endpoints and EFX may not run there).
4. Restarts the Windows Audio service (`Audiosrv`) unless told not to.

`uninstall(guid)` puts `Original` back in the slot (or deletes the value if it was ""), removes the device's record, and
when no device is left, unregisters the COM class. It never touches Equalizer APO's own keys.
