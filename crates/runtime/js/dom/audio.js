// Web Audio: sources started in one task render to one PCM WAV, played by the <audio> player. Gain and biquad
// nodes are linear, so each source renders along its own paths and the results add up.
const audioCap = 10,
  audioTail = 0.1;
// The nominal ranges of the spec, as floats like Chromium: 1200 log2(FLT_MAX) cents and 40 log10(FLT_MAX) dB.
const detuneMax = Math.fround(1200 * Math.log2(3.4028234663852886e38)),
  gainMax = Math.fround(40 * Math.log10(3.4028234663852886e38));
class AudioParam {
  constructor(context, value, min = -3.4028234663852886e38, max = 3.4028234663852886e38) {
    this._context = context;
    this.defaultValue = this._value = value;
    this.minValue = min;
    this.maxValue = max;
    this.automationRate = 'a-rate';
    this._events = [];
  }
  get value() {
    return this._events.length
      ? this._at(this._context.currentTime)
      : Math.min(this.maxValue, Math.max(this.minValue, this._value));
  }
  set value(value) {
    value = +value;
    if (!Number.isFinite(value)) throw new TypeError('The value is not finite');
    if (this._events.length) this.setValueAtTime(value, this._context.currentTime);
    else this._value = value;
  }
  _add(kind, value, time, extra) {
    value = +value;
    time = +time;
    if (!Number.isFinite(value) || !Number.isFinite(time) || time < 0)
      throw new RangeError('The value or time is not valid');
    const at = this._events.findLastIndex(event => event[1] <= time) + 1;
    this._events.splice(at, 0, [kind, time, value, extra]);
    return this;
  }
  setValueAtTime(value, time) {
    return this._add(0, value, time);
  }
  linearRampToValueAtTime(value, time) {
    return this._add(1, value, time);
  }
  exponentialRampToValueAtTime(value, time) {
    if (!+value) throw new RangeError('The value must not be 0');
    return this._add(2, value, time);
  }
  setTargetAtTime(value, time, constant) {
    if (!(+constant >= 0)) throw new RangeError('The time constant must not be negative');
    return this._add(3, value, time, +constant);
  }
  setValueCurveAtTime(values, time, duration) {
    values = [...values];
    this._add(0, values[0], time);
    values.forEach((value, i) => i && this._add(1, value, time + (duration * i) / (values.length - 1)));
    return this;
  }
  cancelScheduledValues(time) {
    this._events = this._events.filter(event => event[1] < time);
    return this;
  }
  cancelAndHoldAtTime(time) {
    const value = this._at(time);
    this.cancelScheduledValues(time);
    return this._add(0, value, time);
  }
  // The value at a time, as the spec's automation timeline gives it, clamped to the nominal range.
  _at(time) {
    let value = this._value,
      from = 0,
      target = null,
      out = null;
    const settled = at =>
      target
        ? target[2] + (value - target[2]) * (target[3] ? Math.exp(-(at - target[1]) / target[3]) : 0)
        : value;
    for (const event of this._events) {
      const [kind, at, to] = event;
      if (time < at) {
        if (kind === 1 || kind === 2) {
          const start = settled(from),
            t = (time - from) / (at - from);
          out = kind === 1 ? start + (to - start) * t : start * to > 0 ? start * (to / start) ** t : start;
        }
        break;
      }
      value = kind === 3 ? settled(at) : to;
      target = kind === 3 ? event : null;
      from = at;
    }
    return Math.min(this.maxValue, Math.max(this.minValue, out ?? settled(time)));
  }
  // The values of a run of frames. Like `_at`, but it walks the events once, since the times only grow.
  _run(start, rate, length) {
    const out = new Float32Array(length),
      events = this._events,
      count = events.length;
    const min = this.minValue,
      max = this.maxValue;
    if (!count) return out.fill(Math.min(max, Math.max(min, this._value)));
    let value = this._value,
      from = 0,
      target = null,
      next = 0;
    const settled = at =>
      target
        ? target[2] + (value - target[2]) * (target[3] ? Math.exp(-(at - target[1]) / target[3]) : 0)
        : value;
    for (let i = 0; i < length; i++) {
      const time = start + i / rate;
      for (; next < count && !(time < events[next][1]); next++) {
        const event = events[next],
          kind = event[0],
          at = event[1];
        value = kind === 3 ? settled(at) : event[2];
        target = kind === 3 ? event : null;
        from = at;
      }
      let v;
      if (next === count) v = settled(time);
      else {
        const [kind, at, to] = events[next];
        if (kind === 1 || kind === 2) {
          const begin = settled(from),
            t = (time - from) / (at - from);
          v = kind === 1 ? begin + (to - begin) * t : begin * to > 0 ? begin * (to / begin) ** t : begin;
        } else v = settled(time);
      }
      out[i] = Math.min(max, Math.max(min, v));
    }
    return out;
  }
}
class AudioNode extends EventTarget {
  constructor(context) {
    super();
    this.context = context;
    this._outputs = new Set();
    this.channelCount = 2;
    this.channelCountMode = 'max';
    this.channelInterpretation = 'speakers';
  }
  get numberOfInputs() {
    return 1;
  }
  get numberOfOutputs() {
    return 1;
  }
  // Connections to an AudioParam do nothing.
  connect(target) {
    if (target instanceof AudioNode) this._outputs.add(target);
    return target;
  }
  disconnect(target) {
    if (target === undefined) this._outputs.clear();
    else this._outputs.delete(target);
  }
  _process(channels) {
    return channels;
  }
}
const audioOptions = (node, options = {}) => {
  for (const [key, value] of Object.entries(options))
    if (node[key] instanceof AudioParam) node[key].value = value;
    else if (key in node) node[key] = value;
  return node;
};
class GainNode extends AudioNode {
  constructor(context, options) {
    super(context);
    this.gain = new AudioParam(context, 1);
    audioOptions(this, options);
  }
  _process(channels, start, rate) {
    const gain = this.gain._run(start, rate, channels[0].length);
    for (const data of channels) for (let i = 0; i < data.length; i++) data[i] *= gain[i];
    return channels;
  }
}
const filterTypes = [
  'lowpass',
  'highpass',
  'bandpass',
  'lowshelf',
  'highshelf',
  'peaking',
  'notch',
  'allpass'
];
class BiquadFilterNode extends AudioNode {
  constructor(context, options) {
    super(context);
    this._type = 'lowpass';
    Object.assign(this, {
      frequency: new AudioParam(context, 350, 0, context.sampleRate / 2),
      detune: new AudioParam(context, 0, -detuneMax, detuneMax),
      Q: new AudioParam(context, 1),
      gain: new AudioParam(context, 0, undefined, gainMax)
    });
    audioOptions(this, options);
  }
  get type() {
    return this._type;
  }
  set type(value) {
    if (filterTypes.includes(value)) this._type = value;
  }
  // The coefficients of the spec, from the Audio EQ Cookbook, b0 b1 b2 a1 a2 over a0.
  _coefficients(frequency, detune, q, gain, rate) {
    const f = Math.min(frequency * 2 ** (detune / 1200), rate / 2) / rate,
      w = 2 * Math.PI * f,
      cos = Math.cos(w),
      sin = Math.sin(w),
      A = 10 ** (gain / 40);
    if (f <= 0 || f >= 0.5) {
      const open = this._type === 'lowpass' ? f > 0 : this._type === 'highpass' ? f <= 0 : true;
      return [open ? 1 : 0, 0, 0, 0, 0];
    }
    const qdb = sin / (2 * 10 ** (q / 20)),
      aq = sin / (2 * Math.max(q, 1e-4)),
      as = (sin / 2) * Math.SQRT2,
      root = 2 * Math.sqrt(A) * as;
    const [b0, b1, b2, a0, a1, a2] = {
      lowpass: [(1 - cos) / 2, 1 - cos, (1 - cos) / 2, 1 + qdb, -2 * cos, 1 - qdb],
      highpass: [(1 + cos) / 2, -(1 + cos), (1 + cos) / 2, 1 + qdb, -2 * cos, 1 - qdb],
      bandpass: [aq, 0, -aq, 1 + aq, -2 * cos, 1 - aq],
      notch: [1, -2 * cos, 1, 1 + aq, -2 * cos, 1 - aq],
      allpass: [1 - aq, -2 * cos, 1 + aq, 1 + aq, -2 * cos, 1 - aq],
      peaking: [1 + aq * A, -2 * cos, 1 - aq * A, 1 + aq / A, -2 * cos, 1 - aq / A],
      lowshelf: [
        A * (A + 1 - (A - 1) * cos + root),
        2 * A * (A - 1 - (A + 1) * cos),
        A * (A + 1 - (A - 1) * cos - root),
        A + 1 + (A - 1) * cos + root,
        -2 * (A - 1 + (A + 1) * cos),
        A + 1 + (A - 1) * cos - root
      ],
      highshelf: [
        A * (A + 1 + (A - 1) * cos + root),
        -2 * A * (A - 1 + (A + 1) * cos),
        A * (A + 1 + (A - 1) * cos - root),
        A + 1 - (A - 1) * cos + root,
        2 * (A - 1 - (A + 1) * cos),
        A + 1 - (A - 1) * cos - root
      ]
    }[this._type];
    return [b0 / a0, b1 / a0, b2 / a0, a1 / a0, a2 / a0];
  }
  _process(channels, start, rate) {
    const length = channels[0].length,
      params = [this.frequency, this.detune, this.Q, this.gain].map(param => param._run(start, rate, length));
    for (const data of channels) {
      let x1 = 0,
        x2 = 0,
        y1 = 0,
        y2 = 0,
        c;
      for (let i = 0; i < length; i++) {
        // New coefficients for each block of 128 frames, as browsers compute them.
        if (i % 128 === 0)
          c = this._coefficients(params[0][i], params[1][i], params[2][i], params[3][i], rate);
        const x = data[i],
          y = c[0] * x + c[1] * x1 + c[2] * x2 - c[3] * y1 - c[4] * y2;
        x2 = x1;
        x1 = x;
        y2 = y1;
        y1 = Math.abs(y) < 1e-30 ? 0 : y;
        data[i] = y1;
      }
    }
    return channels;
  }
  getFrequencyResponse(frequencies, magnitudes, phases) {
    const rate = this.context.sampleRate,
      [b0, b1, b2, a1, a2] = this._coefficients(
        this.frequency.value,
        this.detune.value,
        this.Q.value,
        this.gain.value,
        rate
      );
    frequencies.forEach((frequency, i) => {
      const w = (2 * Math.PI * frequency) / rate,
        [c1, s1, c2, s2] = [Math.cos(w), -Math.sin(w), Math.cos(2 * w), -Math.sin(2 * w)];
      const [nr, ni, dr, di] = [
          b0 + b1 * c1 + b2 * c2,
          b1 * s1 + b2 * s2,
          1 + a1 * c1 + a2 * c2,
          a1 * s1 + a2 * s2
        ],
        d = dr * dr + di * di;
      const [re, im] = [(nr * dr + ni * di) / d, (ni * dr - nr * di) / d];
      magnitudes[i] = Math.hypot(re, im);
      phases[i] = Math.atan2(im, re);
    });
  }
}
class AudioDestinationNode extends AudioNode {
  get maxChannelCount() {
    return 2;
  }
}
class AudioBuffer {
  constructor(options, duration) {
    // Decoded files keep their encoded data, so the <audio> player plays them whole.
    if (typeof options === 'string') {
      this._url = options;
      this.duration = duration;
      this.length = Math.round(duration * 48000);
      this.sampleRate = 48000;
      this.numberOfChannels = 2;
      return;
    }
    const { numberOfChannels = 1, length, sampleRate } = options;
    if (!(
      numberOfChannels >= 1 &&
      numberOfChannels <= 32 &&
      length >= 1 &&
      sampleRate >= 3000 &&
      sampleRate <= 768000
    ))
      throw new DOMException('The buffer size is not supported', 'NotSupportedError');
    Object.assign(this, {
      numberOfChannels,
      length: length >>> 0,
      sampleRate,
      duration: (length >>> 0) / sampleRate
    });
    this._data = Array.from({ length: numberOfChannels }, () => new Float32Array(this.length));
  }
  _channel(channel) {
    if (!this._data) throw new DOMException('A decoded buffer has no samples', 'NotSupportedError');
    const data = this._data[channel];
    if (!data) throw new DOMException('The channel does not exist', 'IndexSizeError');
    return data;
  }
  getChannelData(channel) {
    return this._channel(channel);
  }
  copyFromChannel(destination, channel, start = 0) {
    destination.set(this._channel(channel).subarray(start, start + destination.length));
  }
  copyToChannel(source, channel, start = 0) {
    this._channel(channel).set(source.subarray(0, this.length - start), start);
  }
}
class AudioScheduledSourceNode extends AudioNode {
  start(when = 0) {
    if (this._start !== undefined)
      throw new DOMException('The source has already started', 'InvalidStateError');
    this._start = Math.max(+when, this.context.currentTime);
    this.context._schedule(this);
  }
  stop(when = 0) {
    if (this._start === undefined) throw new DOMException('The source has not started', 'InvalidStateError');
    this._stop = Math.max(+when, this._start);
    this._audio?._close();
    this._audio = null;
  }
  _ended() {
    const event = new Event('ended');
    this.dispatchEvent(event);
  }
}
const waveTypes = ['sine', 'square', 'sawtooth', 'triangle'];
class PeriodicWave {
  constructor(context, { real, imag, disableNormalization = false } = {}) {
    const r = real === undefined ? null : Float32Array.from(real),
      i = imag === undefined ? null : Float32Array.from(imag);
    this._real = r ?? (i ? new Float32Array(i.length) : Float32Array.of(0, 0));
    this._imag = i ?? (r ? new Float32Array(r.length) : Float32Array.of(0, 1));
    if (this._real.some(v => !Number.isFinite(v)) || this._imag.some(v => !Number.isFinite(v)))
      throw new TypeError('The provided float value is non-finite.');
    if (this._real.length !== this._imag.length || this._real.length < 2)
      throw new DOMException(
        `The lengths of the real (${this._real.length}) and imaginary (${this._imag.length}) arrays must match and be at least 2`,
        'IndexSizeError'
      );
    this._real[0] = this._imag[0] = 0;
    this._scale = 1;
    if (disableNormalization) return;
    // As in Chromium, the scale makes the peak of the table with all partials 1. A few partials are summed at each
    // point of the table, more take an inverse FFT of the table size.
    const rate = context.sampleRate,
      n = rate <= 24000 ? 2048 : rate <= 88200 ? 4096 : 16384,
      count = Math.min(this._real.length, n / 2),
      ar = this._real,
      ai = this._imag;
    let peak = 0;
    if (count - 1 <= Math.log2(n)) {
      const c1 = Math.cos((2 * Math.PI) / n),
        s1 = Math.sin((2 * Math.PI) / n);
      for (let i = 0, wr = 1, wi = 0; i < n; i++) {
        let sum = 0,
          zr = wr,
          zi = wi;
        for (let k = 1; k < count; k++) {
          sum += ar[k] * zr + ai[k] * zi;
          const t = zr * wr - zi * wi;
          zi = zr * wi + zi * wr;
          zr = t;
        }
        peak = Math.max(peak, Math.abs(sum));
        const t = wr * c1 - wi * s1;
        wi = wr * s1 + wi * c1;
        wr = t;
      }
    } else {
      const re = new Float64Array(n),
        im = new Float64Array(n);
      for (let k = 1; k < count; k++) {
        re[k] = ar[k];
        im[k] = -ai[k];
      }
      for (let i = 1, j = 0; i < n; i++) {
        let bit = n >> 1;
        for (; j & bit; bit >>= 1) j ^= bit;
        j ^= bit;
        if (i < j) {
          let t = re[i];
          re[i] = re[j];
          re[j] = t;
          t = im[i];
          im[i] = im[j];
          im[j] = t;
        }
      }
      for (let size = 2; size <= n; size <<= 1)
        for (let k = 0, half = size / 2; k < half; k++) {
          const c = Math.cos((2 * Math.PI * k) / size),
            s = Math.sin((2 * Math.PI * k) / size);
          for (let a = k; a < n; a += size) {
            const b = a + half,
              tr = re[b] * c - im[b] * s,
              ti = re[b] * s + im[b] * c;
            re[b] = re[a] - tr;
            im[b] = im[a] - ti;
            re[a] += tr;
            im[a] += ti;
          }
        }
      for (let i = 0; i < n; i++) peak = Math.max(peak, Math.abs(re[i]));
    }
    if (peak) this._scale = 1 / peak;
  }
}
class OscillatorNode extends AudioScheduledSourceNode {
  constructor(context, options) {
    super(context);
    this._type = 'sine';
    this.frequency = new AudioParam(context, 440, -context.sampleRate / 2, context.sampleRate / 2);
    this.detune = new AudioParam(context, 0, -detuneMax, detuneMax);
    audioOptions(this, options);
  }
  get type() {
    return this._type;
  }
  set type(value) {
    if (value === 'custom') throw new DOMException('Use setPeriodicWave()', 'InvalidStateError');
    if (waveTypes.includes(value)) {
      this._type = value;
      this._wave = null;
    }
  }
  setPeriodicWave(wave) {
    this._wave = wave;
    this._type = 'custom';
  }
  _render(rate, length, frames) {
    const out = new Float32Array(length),
      frequency = this.frequency._run(this._start, rate, frames),
      detune = this.detune._run(this._start, rate, frames),
      wave = this._wave;
    // Square and sawtooth waves smooth their steps (polyBLEP), so they don't alias.
    const blep = (t, dt) =>
      t < dt ? ((t /= dt), t + t - t * t - 1) : t > 1 - dt ? ((t = (t - 1) / dt), t * t + t + t + 1) : 0;
    let phase = 0;
    for (let i = 0; i < frames; i++) {
      const dt = Math.min(0.5, Math.abs((frequency[i] * 2 ** (detune[i] / 1200)) / rate)),
        t = phase;
      let value;
      switch (wave ? 'custom' : this._type) {
        case 'sine':
          value = Math.sin(2 * Math.PI * t);
          break;
        case 'square':
          value = (t < 0.5 ? 1 : -1) + blep(t, dt) - blep((t + 0.5) % 1, dt);
          break;
        case 'sawtooth':
          value = 2 * t - 1 - blep(t, dt);
          break;
        case 'triangle':
          value = 1 - 4 * Math.abs(t - 0.5);
          break;
        default:
          value = 0;
          for (let k = 1; k < Math.min(wave._real.length, 1 / (2 * dt)); k++)
            value +=
              (wave._real[k] ?? 0) * Math.cos(2 * Math.PI * k * t) +
              (wave._imag[k] ?? 0) * Math.sin(2 * Math.PI * k * t);
          value *= wave._scale;
      }
      out[i] = value;
      phase = (phase + Math.sign(frequency[i]) * dt + 1) % 1;
    }
    return [out];
  }
}
class AudioBufferSourceNode extends AudioScheduledSourceNode {
  buffer = null;
  loop = false;
  loopStart = 0;
  loopEnd = 0;
  constructor(context, options) {
    super(context);
    this.playbackRate = new AudioParam(context, 1);
    this.detune = new AudioParam(context, 0);
    audioOptions(this, options);
  }
  start(when = 0, offset = 0, duration) {
    this._offset = Math.max(0, +offset || 0);
    super.start(when);
    if (duration !== undefined) this._stop = this._start + Math.max(0, +duration);
  }
  _render(rate, length, frames) {
    const buffer = this.buffer,
      speed = this.playbackRate._run(this._start, rate, frames),
      detune = this.detune._run(this._start, rate, frames),
      step = buffer.sampleRate / rate;
    const [low, high] =
      this.loop && this.loopEnd > this.loopStart
        ? [this.loopStart * buffer.sampleRate, Math.min(this.loopEnd * buffer.sampleRate, buffer.length)]
        : [0, buffer.length];
    const input = buffer._data.slice(0, 2),
      out = input.map(() => new Float32Array(length));
    let at = this._offset * buffer.sampleRate;
    for (let i = 0; i < frames; i++) {
      if (this.loop && at >= high) at = low + ((at - low) % Math.max(1, high - low));
      if (at >= buffer.length || at < 0) break;
      const index = at | 0,
        t = at - index;
      for (let c = 0; c < input.length; c++) {
        const data = input[c];
        out[c][i] = data[index] + ((data[index + 1] ?? (this.loop ? data[low | 0] : 0)) - data[index]) * t;
      }
      at += step * speed[i] * 2 ** (detune[i] / 1200);
    }
    return out;
  }
  // The playing time of the source, or undefined when it plays until stopped.
  get _length() {
    const buffer = this.buffer;
    return !buffer || this.loop
      ? undefined
      : (buffer.duration - this._offset) / Math.max(1e-3, this.playbackRate.value);
  }
}
// A 32-bit float WAV file of interleaved channels.
const wav = (channels, rate) => {
  const frames = channels[0].length,
    bytes = new DataView(new ArrayBuffer(44 + frames * channels.length * 4)),
    text = (at, value) => [...value].forEach((char, i) => bytes.setUint8(at + i, char.charCodeAt(0)));
  text(0, 'RIFF');
  bytes.setUint32(4, 36 + frames * channels.length * 4, true);
  text(8, 'WAVEfmt ');
  bytes.setUint32(16, 16, true);
  bytes.setUint16(20, 3, true);
  bytes.setUint16(22, channels.length, true);
  bytes.setUint32(24, rate, true);
  bytes.setUint32(28, rate * channels.length * 4, true);
  bytes.setUint16(32, channels.length * 4, true);
  bytes.setUint16(34, 32, true);
  text(36, 'data');
  bytes.setUint32(40, frames * channels.length * 4, true);
  // Every platform is little-endian, as WAV is.
  const samples = new Float32Array(bytes.buffer, 44),
    count = channels.length;
  for (let c = 0; c < count; c++) {
    const data = channels[c];
    for (let i = 0, at = c; i < frames; i++, at += count) samples[at] = data[i];
  }
  return bytes.buffer;
};
class AudioContext extends EventTarget {
  state = 'running';
  sampleRate = 48000;
  baseLatency = 0.01;
  outputLatency = 0.02;
  _start = performance.now();
  _pending = [];
  constructor(options) {
    super();
    if (options?.sampleRate) this.sampleRate = +options.sampleRate;
    this.destination = new AudioDestinationNode(this);
    this.listener = {};
  }
  get currentTime() {
    return (performance.now() - this._start) / 1000;
  }
  _set(state) {
    if (this.state === 'closed')
      return Promise.reject(new DOMException('The context is closed', 'InvalidStateError'));
    this.state = state;
    const event = new Event('statechange');
    this.dispatchEvent(event);
    return Promise.resolve();
  }
  resume() {
    return this.state === 'running' ? Promise.resolve() : this._set('running');
  }
  suspend() {
    return this._set('suspended');
  }
  close() {
    return this._set('closed');
  }
  getOutputTimestamp() {
    return { contextTime: this.currentTime, performanceTime: performance.now() };
  }
  createGain() {
    return new GainNode(this);
  }
  createBufferSource() {
    return new AudioBufferSourceNode(this);
  }
  createOscillator() {
    return new OscillatorNode(this);
  }
  createBiquadFilter() {
    return new BiquadFilterNode(this);
  }
  createBuffer(numberOfChannels, length, sampleRate) {
    return new AudioBuffer({ numberOfChannels, length, sampleRate });
  }
  createPeriodicWave(real, imag, options) {
    if (arguments.length < 2)
      throw new TypeError(
        `Failed to execute 'createPeriodicWave' on 'BaseAudioContext': 2 arguments required, but only ${arguments.length} present.`
      );
    if (typeof real?.[Symbol.iterator] !== 'function' || typeof imag?.[Symbol.iterator] !== 'function')
      throw new TypeError(
        "Failed to execute 'createPeriodicWave' on 'BaseAudioContext': The provided value cannot be converted to a sequence."
      );
    return new PeriodicWave(this, { real, imag, disableNormalization: options?.disableNormalization });
  }
  decodeAudioData(data, done, failed) {
    const url = URL.createObjectURL(new Blob([data])),
      audio = new Audio(url);
    const result = new Promise((resolve, reject) => {
      audio.addEventListener('loadedmetadata', () => {
        audio._close();
        resolve(new AudioBuffer(url, audio.duration));
      });
      audio.addEventListener('error', () =>
        reject(new DOMException('The audio cannot be decoded', 'EncodingError'))
      );
      audio.load();
    });
    if (done || failed) result.then(done, failed);
    return result;
  }
  _schedule(source) {
    if (source.buffer?._url) return this._playFile(source);
    if (source instanceof AudioBufferSourceNode && !source.buffer) return;
    if (!this._pending.length) queueMicrotask(() => this._render());
    this._pending.push(source);
  }
  _playFile(source) {
    let volume = 1,
      node = [...source._outputs][0];
    while (node && !(node instanceof AudioDestinationNode)) {
      volume *= node.gain?.value ?? 1;
      node = [...node._outputs][0];
    }
    const audio = (source._audio = new Audio(source.buffer._url));
    audio.volume = node ? Math.min(1, Math.max(0, volume)) : 0;
    audio.loop = source.loop;
    audio.playbackRate = source.playbackRate.value;
    audio.currentTime = source._offset;
    audio.addEventListener('ended', () => {
      audio._close();
      source._ended();
    });
    setTimeout(
      () => source._audio === audio && audio.play().catch(() => {}),
      Math.max(0, source._start - this.currentTime) * 1000
    );
  }
  // Renders the sources that started in this task into one sound.
  _render() {
    const sources = this._pending,
      rate = this.sampleRate;
    this._pending = [];
    const begin = Math.min(...sources.map(source => source._start));
    const ends = sources.map(
      source =>
        source._start +
        Math.min(audioCap, (source._stop ?? Infinity) - source._start, source._length ?? Infinity)
    );
    const [mix, heard] = this._mix(
      sources,
      ends,
      begin,
      Math.ceil((Math.max(...ends) + audioTail - begin) * rate),
      2
    );
    sources.forEach((source, i) =>
      setTimeout(() => source._ended(), Math.max(0, ends[i] - this.currentTime) * 1000)
    );
    if (!heard || this.state === 'closed') return;
    const url = URL.createObjectURL(new Blob([wav(mix, rate)], { type: 'audio/wav' })),
      audio = new Audio(url);
    const done = () => {
      audio._close();
      URL.revokeObjectURL(url);
    };
    audio.addEventListener('ended', done);
    setTimeout(() => audio.play().catch(done), Math.max(0, begin - this.currentTime) * 1000);
  }
  // Adds each source along its paths to the destination, into channels of `length` frames from `begin`.
  _mix(sources, ends, begin, length, count) {
    const rate = this.sampleRate,
      mix = Array.from({ length: count }, () => new Float32Array(length));
    let heard = false;
    const walk = (node, channels, start, depth = 0) => {
      if (depth > 64) return;
      if (node instanceof AudioDestinationNode) {
        heard = true;
        const at = Math.round((start - begin) * rate);
        mix.forEach((data, c) => {
          const input = channels[Math.min(c, channels.length - 1)];
          for (let i = Math.max(0, -at); i < input.length && at + i < data.length; i++)
            data[at + i] += input[i];
        });
        return;
      }
      const outputs = [...node._outputs];
      outputs.forEach((next, i) =>
        walk(
          next,
          next._process(i < outputs.length - 1 ? channels.map(data => data.slice()) : channels, start, rate),
          start,
          depth + 1
        )
      );
    };
    sources.forEach((source, i) => {
      const frames = Math.max(0, Math.round((ends[i] - source._start) * rate));
      walk(source, source._render(rate, frames + Math.round(audioTail * rate), frames), source._start);
    });
    return [mix, heard];
  }
}
class OfflineAudioContext extends AudioContext {
  constructor(channels, length, sampleRate) {
    const options =
      typeof channels === 'object' ? channels : { numberOfChannels: channels, length, sampleRate };
    super(options);
    this.length = options.length >>> 0;
    this._channels = options.numberOfChannels ?? 1;
    this.state = 'suspended';
  }
  get currentTime() {
    return 0;
  }
  _schedule(source) {
    if (source.buffer?._url)
      throw new DOMException('Decoded files cannot render offline', 'NotSupportedError');
    if (source instanceof OscillatorNode || source.buffer) this._pending.push(source);
  }
  startRendering() {
    const sources = this._pending,
      end = this.length / this.sampleRate;
    this._pending = [];
    const ends = sources.map(source =>
      Math.min(end, source._stop ?? end, source._start + (source._length ?? end))
    );
    const buffer = new AudioBuffer({
      numberOfChannels: this._channels,
      length: this.length,
      sampleRate: this.sampleRate
    });
    buffer._data = this._mix(sources, ends, 0, this.length, this._channels)[0];
    this.state = 'closed';
    const event = Object.assign(new Event('complete'), { renderedBuffer: buffer });
    setTimeout(() => {
      sources.forEach(source => source._ended());
      this.dispatchEvent(event);
    });
    return Promise.resolve(buffer);
  }
}
internal.__appsHandlers(AudioScheduledSourceNode.prototype, ['ended']);
internal.__appsHandlers(AudioContext.prototype, ['statechange']);
internal.__appsHandlers(OfflineAudioContext.prototype, ['complete']);
