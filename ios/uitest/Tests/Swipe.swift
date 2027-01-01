import XCTest

final class Swipe: WalnutCase {
    let left = CGVector(dx: 0.15, dy: 0.5)
    let right = CGVector(dx: 0.85, dy: 0.5)

    func testSwipeSwitchesNuts() {
        hatchHazel()
        app.buttons["Hatch Hazel"].tap()
        XCTAssertTrue(title("Hazel").waitForExistence(timeout: 20))
        type("For Hazel only")
        swipePage(from: right, to: left)
        XCTAssertTrue(title("Hazel").exists)
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.1, dy: 0.45)).tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 5), "tap")
        composer.tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
        swipePage(from: CGVector(dx: 0.1, dy: 0.2), to: CGVector(dx: 0.1, dy: 0.5))
        XCTAssertTrue(app.keyboards.firstMatch.waitForNonExistence(timeout: 5), "drag")
        shoot("hazel")
        swipePage(from: left, to: right)
        XCTAssertTrue(title("Gizmo").waitForExistence(timeout: 5))
        XCTAssertFalse((composer.value as? String ?? "").contains("Hazel only"))
        swipePage(from: left, to: right)
        XCTAssertTrue(app.buttons["Open Gizmo"].waitForExistence(timeout: 5))
        shoot("mosaic")
        app.buttons["Open Gizmo"].tap()
        XCTAssertTrue(title("Gizmo").waitForExistence(timeout: 5))
        swipePage(from: left, to: right)
        XCTAssertTrue(app.buttons["Open Hazel"].waitForExistence(timeout: 5))
        app.buttons["Open Hazel"].tap()
        XCTAssertTrue(title("Hazel").waitForExistence(timeout: 5))
        swipePage(from: right, to: left)
        XCTAssertTrue(text("Someone new?").waitForExistence(timeout: 5))
        XCTAssertTrue(app.navigationBars.staticTexts["New Nut"].waitForExistence(timeout: 5))
        shoot("hatch-page")
        let preview = app.buttons["Pet the Nut"]
        preview.tap()
        XCTAssertEqual(preview.value as? String, "awake and ready")
        for _ in 0..<12 where preview.value as? String != "Playing dead" { preview.tap() }
        XCTAssertEqual(preview.value as? String, "Playing dead")
        shoot("playing-dead")
        let resting = NSPredicate(format: "value == %@", "resting peacefully")
        expectation(for: resting, evaluatedWith: preview)
        waitForExpectations(timeout: 5)
        swipePage(from: left, to: right)
        XCTAssertTrue(title("Hazel").waitForExistence(timeout: 5))
        openSheet()
        shoot("nut-sheet")
        app.buttons["Done"].firstMatch.tap()

        swipePage(from: left, to: right)
        XCTAssertTrue(title("Gizmo").waitForExistence(timeout: 5))
        swipePage(from: left, to: right)
        let card = app.buttons["mosaic-hatch"]
        XCTAssertTrue(card.waitForExistence(timeout: 5))
        XCTAssertTrue(app.navigationBars.buttons["New chat"].waitForNonExistence(timeout: 5))
        XCTAssertFalse(app.navigationBars.buttons["Chats"].exists)
        card.tap()
        XCTAssertTrue(app.buttons["Pip"].waitForExistence(timeout: 5))
        app.buttons["Pip"].tap()
        app.buttons["Hatch Pip"].tap()
        XCTAssertTrue(title("Pip").waitForExistence(timeout: 20))
        XCTAssertTrue(app.navigationBars.buttons["Chats"].waitForExistence(timeout: 5))
        shoot("hatched-from-card")
        swipePage(from: left, to: right)
        XCTAssertTrue(title("Hazel").waitForExistence(timeout: 5))
    }

    func testDiagonalScrollKeepsNut() {
        XCTAssertTrue(title("Hazel").waitForExistence(timeout: 20) || title("Gizmo").exists)
        let name = title("Hazel").exists ? "Hazel" : "Gizmo"
        for step in 0..<10 {
            let up = step % 2 == 0
            swipePage(
                from: CGVector(dx: step % 3 == 0 ? 0.7 : 0.35, dy: up ? 0.75 : 0.35),
                to: CGVector(dx: step % 3 == 0 ? 0.45 : 0.6, dy: up ? 0.3 : 0.8)
            )
            XCTAssertTrue(title(name).exists, "switched at step \(step)")
        }
    }

    func testEveryScreen() {
        XCTAssertTrue(composer.waitForExistence(timeout: 20))
        shoot("home")
        openSheet()
        shoot("nut-sheet")
        app.swipeUp()
        sleep(1)
        shoot("nut-sheet-full")
        for name in ["Brain", "Details"] {
            button(name).tap()
            sleep(1)
            shoot(name)
            app.navigationBars.buttons.firstMatch.tap()
            sleep(1)
        }
        app.buttons["Done"].firstMatch.tap()
        app.navigationBars.buttons["Chats"].tap()
        sleep(1)
        shoot("chats")
    }
}
