import XCTest

final class Views: WalnutCase {
    private func reveal(_ element: XCUIElement) {
        for _ in 0..<8 where !element.isHittable { app.swipeUp(velocity: .slow) }
        XCTAssertTrue(element.isHittable)
    }

    private func cell(_ label: String) -> XCUIElement { app.staticTexts[label].firstMatch }

    func testViewReactsToControls() {
        send("Show my shells")
        waitForReply()
        let cards = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Shells'")).firstMatch
        XCTAssertTrue(text("Move the slider").waitForExistence(timeout: 5))
        XCTAssertTrue(cards.label.contains("14"), cards.label)
        shoot("view")

        let slider = app.sliders.firstMatch
        XCTAssertTrue(slider.isHittable)
        slider.adjust(toNormalizedSliderPosition: 0.9)
        let fewer = NSPredicate(format: "NOT label CONTAINS '14'")
        wait(for: [expectation(for: fewer, evaluatedWith: cards)], timeout: 5)
        XCTAssertTrue(slider.isHittable)
        shoot("moved")
        slider.adjust(toNormalizedSliderPosition: 0)
        wait(for: [expectation(for: NSPredicate(format: "label CONTAINS '14'"), evaluatedWith: cards)], timeout: 5)

        let search = app.textFields["Search 14 rows"]
        reveal(search)
        let sort = button("Sort by Mass")
        reveal(sort)
        XCTAssertLessThan(cell("Mass (g): 20").frame.minY, cell("Mass (g): 40").frame.minY)
        sort.tap()
        sort.tap()
        XCTAssertEqual(sort.value as? String, "Descending")
        XCTAssertLessThan(cell("Mass (g): 280").frame.minY, cell("Mass (g): 260").frame.minY)
        shoot("sorted")

        let add = button("Add a shell")
        reveal(add)
        shoot("drawing")
        add.tap()
        XCTAssertTrue(text("You: Add a new shell for me").waitForExistence(timeout: 10))
        XCTAssertTrue(button("Stop reply").waitForNonExistence(timeout: 20))
    }
}
