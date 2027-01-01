import { describe, expect, it } from 'vitest'
import { arrayBufferToBase64, base64ToBlob, base64ToUint8Array } from './base64'

function toArrayBuffer(bytes: Uint8Array): ArrayBuffer {
  return bytes.buffer.slice(
    bytes.byteOffset,
    bytes.byteOffset + bytes.byteLength,
  ) as ArrayBuffer
}

describe('base64', () => {
  it('round-trips ASCII text', () => {
    const bytes = new TextEncoder().encode('hello AQB')

    const encoded = arrayBufferToBase64(toArrayBuffer(bytes))
    const decoded = base64ToUint8Array(encoded)

    expect(encoded).toBe('aGVsbG8gQVFC')
    expect(Array.from(decoded)).toEqual(Array.from(bytes))
    expect(new TextDecoder().decode(decoded)).toBe('hello AQB')
  })

  it('round-trips arbitrary binary bytes', () => {
    const bytes = new Uint8Array([0, 1, 2, 127, 128, 200, 255])

    const encoded = arrayBufferToBase64(toArrayBuffer(bytes))
    const decoded = base64ToUint8Array(encoded)

    expect(encoded).toBe('AAECf4DI/w==')
    expect(Array.from(decoded)).toEqual(Array.from(bytes))
  })

  it('creates a blob with the requested MIME type and content', async () => {
    const blob = base64ToBlob(btoa('hello'), 'text/plain')

    expect(blob.type).toBe('text/plain')
    expect(blob.size).toBe(5)
    expect(await blob.text()).toBe('hello')
  })
})
