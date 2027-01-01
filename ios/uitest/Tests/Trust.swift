import XCTest

final class Trust: XCTestCase {
    let app = XCUIApplication(bundleIdentifier: "fyi.aor.walnut")

    override func setUp() {
        continueAfterFailure = false
        app.launch()
    }

    override func tearDown() {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.lifetime = .keepAlways
        add(shot)
    }

    func button(_ text: String) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "label CONTAINS[c] %@", text)).firstMatch
    }

    func text(_ text: String) -> XCUIElement {
        app.staticTexts.matching(NSPredicate(format: "label CONTAINS[c] %@", text)).firstMatch
    }

    func send(_ text: String) {
        let composer = app.textViews.firstMatch.exists ? app.textViews.firstMatch : app.textFields.firstMatch
        XCTAssertTrue(composer.waitForExistence(timeout: 10))
        composer.tap()
        composer.typeText(text)
        button("Send to").tap()
    }

    func testRejectedKeyIsNotSaved() {
        XCTAssertTrue(button("Connect AI").waitForExistence(timeout: 20))
        button("Connect AI").tap()
        let key = app.secureTextFields.firstMatch
        XCTAssertTrue(key.waitForExistence(timeout: 5))
        key.tap()
        key.typeText("sk-test-not-a-real-key-0000")
        app.buttons["Save key"].tap()
        XCTAssertTrue(text("OpenAI does not accept this key").waitForExistence(timeout: 20))
        XCTAssertTrue(text("Connect OpenAI").exists)
        XCTAssertFalse(text("Stored in Keychain").exists)
    }

    func testHatchButtonStaysAboveKeyboard() {
        XCTAssertTrue(app.buttons["Hatch a Nut"].firstMatch.waitForExistence(timeout: 20))
        app.buttons["Hatch a Nut"].firstMatch.tap()
        XCTAssertTrue(app.buttons["Hazel"].waitForExistence(timeout: 5))
        app.buttons["Hazel"].tap()
        let keyboard = app.keyboards.firstMatch
        XCTAssertTrue(keyboard.waitForExistence(timeout: 5))
        let hatch = app.buttons["Hatch Hazel"]
        XCTAssertTrue(hatch.waitForExistence(timeout: 5))
        XCTAssertLessThanOrEqual(hatch.frame.maxY, keyboard.frame.minY)
        hatch.tap()
        XCTAssertTrue(button("Send to Hazel").waitForExistence(timeout: 20))
    }

    func testRejectedKeyOffersFix() {
        send("Hello")
        XCTAssertTrue(app.buttons["Fix key"].waitForExistence(timeout: 30))
        XCTAssertTrue(text("OpenAI does not accept your key").isHittable)
        app.buttons["Fix key"].tap()
        XCTAssertTrue(text("Key does not work").waitForExistence(timeout: 5))
    }

    func testExportResultIsVisible() {
        send("Tell me a story")
        XCTAssertTrue(button("Stop reply").waitForExistence(timeout: 10))
        XCTAssertTrue(button("Stop reply").waitForNonExistence(timeout: 60))
        button("Actions and attachments").tap()
        XCTAssertTrue(app.buttons["Save a copy"].waitForExistence(timeout: 5))
        app.buttons["Save a copy"].tap()
        XCTAssertTrue(app.buttons["Continue to Files"].waitForExistence(timeout: 5))
        app.buttons["Continue to Files"].tap()
        XCTAssertTrue(app.buttons["Save"].waitForExistence(timeout: 20))
        app.buttons["Save"].tap()
        let banner = text("Saved Gizmo")
        XCTAssertTrue(banner.waitForExistence(timeout: 10))
        XCTAssertTrue(app.frame.contains(banner.frame))
        XCTAssertTrue(banner.isHittable)
    }
}
