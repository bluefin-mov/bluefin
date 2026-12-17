// AudioWorklet requires registration in its own JS global scope. The input
// never reaches the speakers. Rust owns resampling, coding and transport.
registerProcessor('bluefin-room-input', class extends AudioWorkletProcessor {
  constructor() {
    super()
    this.samples = new Float32Array(1024)
    this.used = 0
    this.port.onmessage = () => { this.closed = true }
  }
  process(inputs) {
    if (this.closed) return false
    const mono = inputs[0]?.[0]
    if (mono) {
      for (const sample of mono) {
        this.samples[this.used++] = sample
        if (this.used === this.samples.length) {
          this.port.postMessage(this.samples)
          this.used = 0
        }
      }
    }
    return true
  }
})
