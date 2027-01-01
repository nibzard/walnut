import XCTest

final class Manage: WalnutCase {
    private func row(_ name: String) -> XCUIElement {
        app.cells.containing(NSPredicate(format: "label CONTAINS[c] %@", name)).firstMatch
    }

    private func replace(_ field: XCUIElement, with new: String) {
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.coordinate(withNormalizedOffset: CGVector(dx: 0.95, dy: 0.5)).tap()
        let old = field.value as? String ?? ""
        field.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: old.count + 2))
        field.typeText(new)
    }

    func testRenameAndDeleteChat() {
        XCTAssertTrue(composer.waitForExistence(timeout: 20))
        app.navigationBars.buttons["Chats"].tap()
        XCTAssertTrue(row("Summer plans").waitForExistence(timeout: 5))
        row("Summer plans").swipeLeft()
        shoot("chat-actions")
        app.buttons["Rename"].tap()
        replace(app.textFields["name"], with: "Beach week")
        shoot("rename-chat")
        app.buttons["Save"].tap()
        XCTAssertTrue(row("Beach week").waitForExistence(timeout: 5))
        XCTAssertFalse(row("Summer plans").exists)
        row("Beach week").tap()
        XCTAssertTrue(text("Pack light").waitForExistence(timeout: 5))
        app.navigationBars.buttons["Chats"].tap()
        XCTAssertTrue(row("Beach week").waitForExistence(timeout: 5))
        row("Beach week").swipeLeft()
        app.buttons["Delete"].firstMatch.tap()
        XCTAssertTrue(app.alerts.buttons["Delete"].waitForExistence(timeout: 5))
        shoot("delete-chat")
        app.alerts.buttons["Delete"].tap()
        XCTAssertTrue(row("Beach week").waitForNonExistence(timeout: 5))
        app.buttons["Done"].firstMatch.tap()
        XCTAssertTrue(text("Answer 60").waitForExistence(timeout: 5))
        sleep(1)
        XCTAssertTrue(isVisible("Cactus"))
        XCTAssertFalse(button("Jump to the newest").exists)
    }

    func testEditAndForgetMemory() {
        openSheet()
        XCTAssertTrue(text("Is called Niko").waitForExistence(timeout: 5))
        text("Is called Niko").tap()
        replace(app.descendants(matching: .any)["fact"].firstMatch, with: "Is called Captain")
        XCTAssertEqual(app.descendants(matching: .any)["fact"].firstMatch.value as? String, "Is called Captain")
        shoot("edit-memory")
        app.buttons["Save"].tap()
        XCTAssertTrue(text("Is called Captain").waitForExistence(timeout: 5))
        shoot("memories")
        row("Is called Captain").swipeLeft()
        app.buttons["Forget"].tap()
        XCTAssertTrue(text("Is called Captain").waitForNonExistence(timeout: 5))
        XCTAssertTrue(text("Has a red bike").exists)
    }

    func testFailedMessageWaitsForTap() {
        send("Unlucky number")
        XCTAssertTrue(app.buttons["Retry"].waitForExistence(timeout: 20))
        XCTAssertTrue(app.buttons["Retry"].isHittable)
        shoot("failed")
        app.terminate()
        app.launch()
        XCTAssertTrue(app.buttons["Retry"].waitForExistence(timeout: 20))
        send("Dragon name")
        XCTAssertTrue(text("The dragon is called Fig").waitForExistence(timeout: 20))
        XCTAssertTrue(app.buttons["Retry"].waitForNonExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts["Stopped."].waitForExistence(timeout: 10))
        sleep(1)
        XCTAssertFalse(app.buttons["Jump to the newest message"].exists)
        shoot("next-message")
    }
}
