// Draws the made-up slides that vision_tests.rs reads. Nothing is captured:
// each picture is drawn from the text below. All content is fictional.
//
//   swift slides.swift <folder>
import AppKit

let width = 1280, height = 720

struct Text {
    let words: String, x: CGFloat, y: CGFloat, size: CGFloat
    var bold = false
}

func draw(_ name: String, paper: NSColor, ink: NSColor, boxes: [NSRect] = [], _ texts: [Text]) {
    let bitmap = NSBitmapImageRep(
        bitmapDataPlanes: nil, pixelsWide: width, pixelsHigh: height, bitsPerSample: 8,
        samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
        bytesPerRow: 0, bitsPerPixel: 0)!
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)
    paper.setFill()
    NSRect(x: 0, y: 0, width: width, height: height).fill()
    NSColor.darkGray.setFill()
    boxes.forEach { $0.fill() }
    for text in texts {
        let font = text.bold ? NSFont.boldSystemFont(ofSize: text.size) : .systemFont(ofSize: text.size)
        let drawn = NSAttributedString(
            string: text.words, attributes: [.font: font, .foregroundColor: ink])
        drawn.draw(at: NSPoint(x: text.x, y: CGFloat(height) - text.y - drawn.size().height))
    }
    let png = bitmap.representation(using: .png, properties: [:])!
    try! png.write(to: URL(fileURLWithPath: CommandLine.arguments[1]).appendingPathComponent(name))
}

let budget = [
    ("Shelving", "£48,000", "Ordered"), ("Lighting", "£31,500", "Quote due 6 May"),
    ("Flooring", "£22,750", "Not started"), ("Contingency", "£10,225", "10%"),
]
draw("budget.png", paper: .white, ink: .black,
    [Text(words: "Harbour Street library refit: budget", x: 80, y: 60, size: 44, bold: true)]
        + budget.enumerated().flatMap { row, line in
            let y = 180 + CGFloat(row) * 80
            return [
                Text(words: line.0, x: 80, y: y, size: 30), Text(words: line.1, x: 480, y: y, size: 30),
                Text(words: line.2, x: 800, y: y, size: 30),
            ]
        })

draw("timeline.png", paper: NSColor(red: 0.1, green: 0.12, blue: 0.2, alpha: 1), ink: .white, [
    Text(words: "Timeline", x: 80, y: 60, size: 44, bold: true),
    Text(words: "• Survey of the reading room: 3 March", x: 80, y: 170, size: 26),
    Text(words: "• Tender opens 21 April and closes 12 May", x: 80, y: 230, size: 26),
    Text(words: "• Works from 9 June, the branch stays open on Saturdays", x: 80, y: 290, size: 26),
    Text(words: "Draft 4. Dates depend on the asbestos report, expected on 14 February.", x: 80, y: 640, size: 14),
])

let faces = [80, 480, 880].map { NSRect(x: $0, y: 220, width: 320, height: 240) }
draw("gallery.png", paper: .black, ink: .white, boxes: faces, [
    Text(words: "Ada Park", x: 90, y: 470, size: 16), Text(words: "Ben Ortiz", x: 490, y: 470, size: 16),
    Text(words: "Cleo Marsh", x: 890, y: 470, size: 16), Text(words: "Mute", x: 500, y: 660, size: 16),
    Text(words: "Share screen", x: 600, y: 660, size: 16), Text(words: "Leave", x: 760, y: 660, size: 16),
])

// A browser window as it might look, one point a pixel: tabs, the address,
// bookmarks, then a call's page with a slide. Every name is made up.
draw("browser.png", paper: .white, ink: .black, [
    Text(words: "Fictional salary review", x: 100, y: 13, size: 12),
    Text(words: "Meet - abc-defg-hij", x: 340, y: 13, size: 12),
    Text(words: "Inbox (3) - Fictional mail", x: 580, y: 13, size: 12),
    Text(words: "meet.google.com/abc-defg-hij", x: 150, y: 53, size: 14),
    Text(words: "Fictional bank", x: 40, y: 92, size: 12),
    Text(words: "Clinic results", x: 180, y: 92, size: 12),
    Text(words: "Garden plan for the spring", x: 80, y: 180, size: 40, bold: true),
    Text(words: "Plant the hedge before the first of March", x: 80, y: 280, size: 26),
    Text(words: "Order gravel for both paths", x: 80, y: 340, size: 26),
    Text(words: "Ada Park", x: 80, y: 670, size: 14),
])
