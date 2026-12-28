/** The same JPEG with its last scan written `more` times again. sharp decodes one made from a baseline JPEG like any other photo. */
export function jpegWithScans(jpeg: Buffer, more: number): Buffer {
  const at = jpeg.lastIndexOf(Buffer.from([0xff, 0xda]))
  return Buffer.concat([jpeg.subarray(0, -2), ...Array<Buffer>(more).fill(jpeg.subarray(at, -2)), jpeg.subarray(-2)])
}
