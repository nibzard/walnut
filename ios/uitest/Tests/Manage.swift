import XCTest

private extension WalnutCase {
    func row(_ name: String) -> XCUIElement {
        app.cells.containing(NSPredicate(format: "label CONTAINS[c] %@", name)).firstMatch
    }
}

final class Manage: WalnutCase {
    private func replace(_ field: XCUIElement, with new: String) {
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.coordinate(withNormalizedOffset: CGVector(dx: 0.95, dy: 0.5)).tap()
        let old = field.value as? String ?? ""
        field.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: old.count + 2))
        field.typeText(new)
    }

    func testArchiveSurvivesRelaunch() {
        XCTAssertTrue(composer.waitForExistence(timeout: 20))
        app.navigationBars.buttons["Chats"].tap()
        let summer = row("Summer plans")
        XCTAssertTrue(summer.waitForExistence(timeout: 5))
        summer.swipeRight()
        app.buttons["Archive"].tap()
        XCTAssertTrue(text("Archived").waitForExistence(timeout: 5))
        app.terminate()
        app.launch()
        XCTAssertTrue(composer.waitForExistence(timeout: 20))
        app.navigationBars.buttons["Chats"].tap()
        let header = text("Archived")
        XCTAssertTrue(header.waitForExistence(timeout: 5))
        XCTAssertGreaterThan(summer.frame.minY, header.frame.minY)
        summer.swipeRight()
        app.buttons["Unarchive"].tap()
        XCTAssertTrue(header.waitForNonExistence(timeout: 5))
        XCTAssertTrue(summer.exists)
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

final class RetryHistory: WalnutCase {
    private func waitForAnswer() {
        XCTAssertTrue(text("Hi! I can").waitForExistence(timeout: 20))
        XCTAssertTrue(button("Stop reply").waitForNonExistence(timeout: 20))
    }

    func testRetryEarlierMessage() {
        XCTAssertTrue(text("Answer 60").waitForExistence(timeout: 20))
        let earlier = text("Question 59 about the garden")
        for _ in 0..<6 where !earlier.isHittable {
            swipePage(from: CGVector(dx: 0.5, dy: 0.4), to: CGVector(dx: 0.5, dy: 0.68))
        }
        XCTAssertTrue(earlier.isHittable)
        earlier.press(forDuration: 0.8)
        app.buttons["Retry message"].tap()
        waitForAnswer()
        XCTAssertTrue(earlier.exists)
        XCTAssertFalse(text("Answer 60").exists)
        earlier.press(forDuration: 0.8)
        app.buttons["Edit message"].tap()
        let editor = app.textViews["edit-message"]
        XCTAssertTrue(editor.waitForExistence(timeout: 5))
        XCTAssertEqual(editor.value as? String, "Question 59 about the garden")
        XCTAssertFalse(app.buttons["Send"].isEnabled)
        app.buttons["Cancel"].tap()
        XCTAssertTrue(earlier.waitForExistence(timeout: 5))
        earlier.press(forDuration: 0.8)
        app.buttons["Edit message"].tap()
        XCTAssertTrue(editor.waitForExistence(timeout: 5))
        editor.typeText(" in spring")
        app.buttons["Send"].tap()
        XCTAssertTrue(text("in spring").waitForExistence(timeout: 5))
        waitForAnswer()
        XCTAssertTrue(text("in spring").exists)
        app.navigationBars.buttons["Chats"].tap()
        XCTAssertTrue(row("Edited ·").waitForExistence(timeout: 5))
        XCTAssertTrue(row("Retry · Question 59").exists)
        row("Question -199").tap()
        XCTAssertTrue(text("Answer 60").waitForExistence(timeout: 5))
    }
}
