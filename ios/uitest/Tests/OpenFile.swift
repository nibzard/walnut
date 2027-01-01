import XCTest

final class OpenFile: WalnutCase {
    private func openFile() {
        openSheet()
        app.swipeUp()
        app.buttons["sheet-open-file"].tap()
        let file = app.cells.matching(NSPredicate(format: "label BEGINSWITH 'Gizmo'")).firstMatch
        XCTAssertTrue(file.waitForExistence(timeout: 20))
        file.tap()
        if app.buttons["Open"].waitForExistence(timeout: 1) { app.buttons["Open"].tap() }
        XCTAssertTrue(app.alerts.buttons["Keep both"].waitForExistence(timeout: 20))
    }

    func testReplaceThenKeepBoth() {
        openSheet()
        app.swipeUp()
        app.buttons["Save a copy"].tap()
        XCTAssertTrue(app.buttons["Continue to Files"].waitForExistence(timeout: 5))
        app.buttons["Continue to Files"].tap()
        XCTAssertTrue(app.buttons["Save"].waitForExistence(timeout: 20))
        app.buttons["Save"].tap()
        XCTAssertTrue(text("Saved Gizmo").waitForExistence(timeout: 20))
        send("Dragon name")
        XCTAssertTrue(text("The dragon is called Fig").waitForExistence(timeout: 20))

        openFile()
        shoot("conflict")
        app.alerts.buttons["Replace with the file"].tap()
        XCTAssertTrue(text("The dragon is called Fig").waitForNonExistence(timeout: 20))
        XCTAssertTrue(text("Answer 60").waitForExistence(timeout: 5))
        XCTAssertTrue(title("Gizmo").exists)
        shoot("replaced")

        openFile()
        app.alerts.buttons["Keep both"].tap()
        XCTAssertTrue(title("Gizmo 2").waitForExistence(timeout: 20))
        XCTAssertTrue(text("Answer 60").waitForExistence(timeout: 5))
        shoot("kept-both")

        let files = XCUIApplication(bundleIdentifier: "com.apple.DocumentsApp")
        files.launch()
        let file = files.cells.matching(NSPredicate(format: "label BEGINSWITH 'Gizmo'")).firstMatch
        XCTAssertTrue(file.waitForExistence(timeout: 20))
        file.tap()
        XCTAssertTrue(app.alerts.buttons["Keep both"].waitForExistence(timeout: 20))
        shoot("opened-from-files")
        app.alerts.buttons["Cancel"].tap()
    }
}
