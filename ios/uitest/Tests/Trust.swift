import XCTest

final class Trust: WalnutCase {
    func testRejectedKeyIsNotSaved() {
        XCTAssertTrue(button("Connect AI").waitForExistence(timeout: 20))
        shoot("no-key")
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

    func testHatchKeepsTheKind() {
        openSheet()
        app.buttons["sheet-hatch"].tap()
        XCTAssertTrue(app.buttons["Pip"].waitForExistence(timeout: 5))
        app.buttons["Pip"].tap()
        app.buttons["kind-pistachio"].tap()
        XCTAssertTrue(app.buttons["kind-pistachio"].isSelected)
        XCTAssertTrue(app.buttons["New look"].isHittable)
        shoot("kinds")
        app.buttons["Hatch Pip"].tap()
        XCTAssertTrue(button("Pip, pistachio").waitForExistence(timeout: 20))
        app.terminate()
        app.launch()
        XCTAssertTrue(button("Pip, pistachio").waitForExistence(timeout: 20))
        shoot("pistachio")
        for _ in 0..<2 where !title("Gizmo").exists {
            swipePage(from: CGVector(dx: 0.15, dy: 0.3), to: CGVector(dx: 0.85, dy: 0.3))
            _ = title("Gizmo").waitForExistence(timeout: 3)
        }
        XCTAssertTrue(button("Gizmo, walnut").waitForExistence(timeout: 5))
    }

    func testHatchButtonStaysAboveKeyboard() {
        hatchHazel()
        let keyboard = app.keyboards.firstMatch
        XCTAssertTrue(keyboard.waitForExistence(timeout: 5))
        let hatch = app.buttons["Hatch Hazel"]
        XCTAssertLessThanOrEqual(hatch.frame.maxY, keyboard.frame.minY)
        shoot("hatch")
        hatch.tap()
        XCTAssertTrue(title("Hazel").waitForExistence(timeout: 20))
        XCTAssertTrue(button("Send to Hazel").exists)
    }

    func testRejectedKeyOffersFix() {
        send("Hello")
        XCTAssertTrue(app.buttons["Fix key"].waitForExistence(timeout: 30))
        XCTAssertTrue(text("OpenAI does not accept your key").isHittable)
        shoot("fix-key")
        app.buttons["Fix key"].tap()
        XCTAssertTrue(text("Key does not work").waitForExistence(timeout: 5))
    }

    func testExportResultIsVisible() {
        openSheet()
        app.swipeUp()
        XCTAssertTrue(app.buttons["Save a copy"].waitForExistence(timeout: 5))
        app.buttons["Save a copy"].tap()
        XCTAssertTrue(app.buttons["Continue to Files"].waitForExistence(timeout: 5))
        app.buttons["Continue to Files"].tap()
        XCTAssertTrue(app.buttons["Save"].waitForExistence(timeout: 20))
        app.buttons["Save"].tap()
        let banner = app.staticTexts.matching(NSPredicate(format: "label MATCHES 'Saved (Gizmo|Hazel).*nut'")).firstMatch
        XCTAssertTrue(banner.waitForExistence(timeout: 10))
        XCTAssertTrue(app.frame.contains(banner.frame))
        XCTAssertTrue(banner.isHittable)
    }
}
