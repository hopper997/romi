import Foundation
import CoreGraphics
import ImageIO
import UniformTypeIdentifiers

//! 原始图 → Romi.png(1024) + Romi.ico。三件事，缺一件图标就废：
//!
//! 1) **从四边洪水填充抠背景**。判据是「非蓝」而不是「近白」——原图右下角带一片米色投影，
//!    近白阈值(RGB>235)漏掉它，那块不透明残留还会把填充挡在外面。
//!    仍然只清与边缘连通的像素：白色字形被蓝色包着，全局阈值会把它一起打穿。
//! 2) **清像素时 RGB 也要一起归零**。上下文是 premultipliedLast，只把 alpha 置 0
//!    会留下 RGB>alpha 的非法预乘数据，缩放时 CoreGraphics 把整张图当不透明处理，
//!    白底原样回来 —— 表现就是「四角必须透明」怎么改都不生效。
//! 3) **裁掉四周的大片留白**。原图主体只占画布 53%，直接缩到 1024 就是「图标一圈空白」。
//!    裁到主体外扩 side/8，主体约占 80%，符合 macOS 图标网格。
let src = URL(fileURLWithPath: CommandLine.arguments[1])
let outDir = CommandLine.arguments[2]
guard let isrc = CGImageSourceCreateWithURL(src as CFURL, nil),
      let img = CGImageSourceCreateImageAtIndex(isrc, 0, nil) else { fatalError("读图失败") }
let w = img.width, h = img.height
var buf = [UInt8](repeating: 0, count: w*h*4)
let cs = CGColorSpaceCreateDeviceRGB()
let info = CGImageAlphaInfo.premultipliedLast.rawValue
let ctx = CGContext(data: &buf, width: w, height: h, bitsPerComponent: 8,
                    bytesPerRow: w*4, space: cs, bitmapInfo: info)!
ctx.draw(img, in: CGRect(x: 0, y: 0, width: w, height: h))

func isBackground(_ i: Int) -> Bool {
    let p = i*4
    return !(Int(buf[p+2]) > Int(buf[p]) + 20)   // 非蓝即背景（白底 + 米色投影）
}
var vis = [Bool](repeating: false, count: w*h)
var stack: [Int] = []
for x in 0..<w { stack.append(x); stack.append((h-1)*w + x) }
for y in 0..<h { stack.append(y*w); stack.append(y*w + w-1) }
var minX = w, minY = h, maxX = -1, maxY = -1
while let i = stack.popLast() {
    if vis[i] || !isBackground(i) { continue }
    vis[i] = true
    buf[i*4] = 0; buf[i*4+1] = 0; buf[i*4+2] = 0; buf[i*4+3] = 0
    let x = i % w, y = i / w
    if x > 0   { stack.append(i-1) }
    if x < w-1 { stack.append(i+1) }
    if y > 0   { stack.append(i-w) }
    if y < h-1 { stack.append(i+w) }
}
for y in 0..<h { for x in 0..<w where !vis[y*w+x] {
    minX = min(minX,x); maxX = max(maxX,x); minY = min(minY,y); maxY = max(maxY,y)
}}
print("主体包围盒 \(minX),\(minY) .. \(maxX),\(maxY)  (\(maxX-minX+1)x\(maxY-minY+1))")
guard maxX >= minX else { fatalError("整张图都被判成背景了") }

// 外扩留边：macOS 图标网格惯例，主体约占画布 80%
let side = max(maxX-minX+1, maxY-minY+1)
let pad = side / 8
let cx = (minX+maxX)/2, cy = (minY+maxY)/2
let half = side/2 + pad
let crop = CGRect(x: max(0, cx-half), y: max(0, cy-half),
                  width: min(w, 2*half), height: min(h, 2*half))

/// 用 CGDataProvider 持有像素，而不是 CGContext(data: &局部数组)。
/// 后者不复制数据，函数一返回缓冲就没了 —— 大图上会读到脏内存。
func makeImage(_ b: [UInt8], _ w: Int, _ h: Int) -> CGImage {
    let provider = CGDataProvider(data: Data(b) as CFData)!
    return CGImage(width: w, height: h, bitsPerComponent: 8, bitsPerPixel: 32,
                   bytesPerRow: w*4, space: cs, bitmapInfo: CGBitmapInfo(rawValue: info),
                   provider: provider, decode: nil, shouldInterpolate: true,
                   intent: .defaultIntent)!
}
let cleaned = makeImage(buf, w, h).cropping(to: crop)!
print("裁剪后 \(cleaned.width)x\(cleaned.height)")

func writePNG(_ image: CGImage, _ path: String) {
    let u = URL(fileURLWithPath: path) as CFURL
    let d = CGImageDestinationCreateWithURL(u, UTType.png.identifier as CFString, 1, nil)!
    CGImageDestinationAddImage(d, image, nil)
    CGImageDestinationFinalize(d)
}
func resized(_ image: CGImage, _ n: Int) -> CGImage {
    let c = CGContext(data: nil, width: n, height: n, bitsPerComponent: 8,
                      bytesPerRow: 0, space: cs, bitmapInfo: info)!
    c.interpolationQuality = .high
    c.draw(image, in: CGRect(x: 0, y: 0, width: n, height: n))
    return c.makeImage()!
}
let r = resized(cleaned, 1024)
// 自检：缩到 1024 后四角必须还是透明。预乘数据一旦非法，这里就会读到白底，
// 而肉眼看 Romi.png 是「蓝色方块没问题」，只有装进 .app 才发现一圈白。
do {
    var chk = [UInt8](repeating: 7, count: 1024*1024*4)
    let cc = CGContext(data: &chk, width: 1024, height: 1024, bitsPerComponent: 8,
                       bytesPerRow: 1024*4, space: cs, bitmapInfo: info)!
    // .copy 而不是默认的 src-over：默认混合会**跳过全透明源像素**，
    // 目标缓冲原样不动，读回来的 0 分不清「真透明」还是「压根没画」。
    cc.setBlendMode(.copy)
    cc.draw(r, in: CGRect(x: 0, y: 0, width: 1024, height: 1024))
    for (x, y) in [(0,0), (1023,0), (0,1023), (1023,1023)] {
        precondition(chk[(y*1024+x)*4+3] == 0, "四角不透明：背景没抠干净或预乘数据非法")
    }
}
writePNG(r, outDir + "/Romi.png")

func bmpEntry(_ image: CGImage, _ n: Int) -> Data {
    var b = [UInt8](repeating: 0, count: n*n*4)
    let c = CGContext(data: &b, width: n, height: n, bitsPerComponent: 8,
                      bytesPerRow: n*4, space: cs, bitmapInfo: info)!
    c.interpolationQuality = .high
    c.draw(image, in: CGRect(x: 0, y: 0, width: n, height: n))
    var d = Data()
    func u32(_ v: UInt32) { withUnsafeBytes(of: v.littleEndian) { d.append(contentsOf: $0) } }
    func u16(_ v: UInt16) { withUnsafeBytes(of: v.littleEndian) { d.append(contentsOf: $0) } }
    u32(40); u32(UInt32(n)); u32(UInt32(n*2)); u16(1); u16(32)
    u32(0); u32(UInt32(n*n*4)); u32(0); u32(0); u32(0); u32(0)
    for y in stride(from: n-1, through: 0, by: -1) {
        for x in 0..<n {
            let p = (y*n + x)*4
            d.append(b[p+2]); d.append(b[p+1]); d.append(b[p]); d.append(b[p+3])
        }
    }
    let maskRow = ((n + 31) / 32) * 4
    d.append(Data(repeating: 0, count: maskRow * n))
    return d
}
let sizes = [16, 24, 32, 48, 64, 128, 256]
let entries = sizes.map { bmpEntry(cleaned, $0) }
var ico = Data()
func w16(_ v: UInt16) { withUnsafeBytes(of: v.littleEndian) { ico.append(contentsOf: $0) } }
func w32(_ v: UInt32) { withUnsafeBytes(of: v.littleEndian) { ico.append(contentsOf: $0) } }
w16(0); w16(1); w16(UInt16(sizes.count))
var off = 6 + 16*sizes.count
for (i, n) in sizes.enumerated() {
    ico.append(UInt8(n == 256 ? 0 : n)); ico.append(UInt8(n == 256 ? 0 : n))
    ico.append(0); ico.append(0); w16(1); w16(32)
    w32(UInt32(entries[i].count)); w32(UInt32(off))
    off += entries[i].count
}
for e in entries { ico.append(e) }
try! ico.write(to: URL(fileURLWithPath: outDir + "/Romi.ico"))
print("ok")
