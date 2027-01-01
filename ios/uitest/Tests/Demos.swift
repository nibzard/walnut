import XCTest

final class Demos: WalnutCase {
    private func openDemos(from name: String) {
        XCTAssertTrue(title(name).waitForExistence(timeout: 20))
        title(name).tap()
        XCTAssertTrue(app.buttons["sheet-hatch"].waitForExistence(timeout: 5))
        let row = app.buttons["sheet-demos"]
        for _ in 0..<4 where !(row.exists && row.isHittable) { app.swipeUp() }
        XCTAssertTrue(row.isHittable)
        app.buttons["sheet-demos"].tap()
        XCTAssertTrue(app.navigationBars["Demo Nuts"].waitForExistence(timeout: 5))
    }

    func testSkipThenAddLater() {
        XCTAssertTrue(app.navigationBars["Meet some Nuts"].waitForExistence(timeout: 20))
        XCTAssertFalse(app.buttons["demo-add"].isEnabled)
        shoot("first-start")
        app.buttons["Skip"].tap()
        XCTAssertTrue(app.navigationBars["Meet some Nuts"].waitForNonExistence(timeout: 5))
        app.terminate()
        app.launch()
        XCTAssertTrue(title("Gizmo").waitForExistence(timeout: 20))
        XCTAssertFalse(app.navigationBars["Meet some Nuts"].waitForExistence(timeout: 3))

        openDemos(from: "Gizmo")
        for name in ["Basil", "Scout", "Cortex"] { app.buttons["demo-\(name)"].tap() }
        app.buttons["demo-Cortex"].tap()
        XCTAssertTrue(app.buttons["demo-Basil"].isSelected)
        XCTAssertFalse(app.buttons["demo-Cortex"].isSelected)
        shoot("chosen")
        app.buttons["Add 2 Nuts"].tap()
        XCTAssertTrue(title("Basil").waitForExistence(timeout: 20))
        XCTAssertTrue(text("His next check is January 9").waitForExistence(timeout: 5))
        shoot("basil")

        openDemos(from: "Basil")
        XCTAssertFalse(app.buttons["demo-Basil"].isEnabled)
        XCTAssertFalse(app.buttons["demo-Scout"].isEnabled)
        XCTAssertTrue(app.buttons["demo-Cortex"].isEnabled)
        shoot("added")
        app.buttons["Cancel"].tap()

        app.terminate()
        app.launch()
        XCTAssertTrue(title("Basil").waitForExistence(timeout: 20))
        swipePage(from: CGVector(dx: 0.85, dy: 0.5), to: CGVector(dx: 0.15, dy: 0.5))
        XCTAssertTrue(title("Scout").waitForExistence(timeout: 5))
        XCTAssertTrue(text("56 of 80").waitForExistence(timeout: 5))
        shoot("scout")
    }
}
