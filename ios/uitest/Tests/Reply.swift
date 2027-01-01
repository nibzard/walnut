import XCTest

final class Reply: WalnutCase {
    private var photo: XCUIElement {
        app.descendants(matching: .any).matching(NSPredicate(format: "label == %@", "Photo of Basque cheesecake")).firstMatch
    }

    private func item(_ label: String) -> XCUIElement {
        app.descendants(matching: .any)
            .matching(NSPredicate(format: "label CONTAINS[c] %@ AND (value == 'Done' OR value == 'Not done')", label))
            .firstMatch
    }

    private func distanceFromPhoto(_ row: XCUIElement) -> CGFloat {
        var bottom: CGFloat, middle: CGFloat
        repeat {
            bottom = photo.frame.maxY
            middle = row.frame.midY
        } while photo.frame.maxY != bottom
        return middle - bottom
    }

    func testRecipeShowsPhotoAndChecklist() {
        send("Show basque recipe")
        XCTAssertTrue(photo.waitForExistence(timeout: 10))
        XCTAssertTrue(button("Stop reply").exists)
        XCTAssertTrue(text("680 g").waitForExistence(timeout: 20))
        sleep(1)
        let before = distanceFromPhoto(text("680 g"))
        shoot("writing")
        XCTAssertLessThan(text("Show basque recipe").frame.minY, app.frame.height * 0.3)
        waitUntilDone()
        XCTAssertTrue(item("680 g").waitForExistence(timeout: 5))
        XCTAssertEqual(distanceFromPhoto(item("680 g")), before, accuracy: 2)
        XCTAssertFalse(item("It sinks").exists)
        item("680 g").tap()
        XCTAssertEqual(item("680 g").value as? String, "Done")
        XCTAssertEqual(item("200 g").value as? String, "Not done")
        shoot("ticked")
        app.terminate()
        app.launch()
        XCTAssertTrue(item("680 g").waitForExistence(timeout: 20))
        XCTAssertEqual(item("680 g").value as? String, "Done")
        for _ in 0..<3 where !photo.isHittable { app.swipeDown() }
        photo.tap()
        XCTAssertTrue(app.buttons["Done"].waitForExistence(timeout: 5))
        shoot("photo")
        app.buttons["Done"].tap()
        XCTAssertTrue(app.buttons["Done"].waitForNonExistence(timeout: 5))
    }

    func testCalculatorChangesWithoutAMessage() {
        send("Scale the cake to 28")
        waitForReply()
        XCTAssertTrue(text("1333 g").waitForExistence(timeout: 5))
        shoot("calculator")
        let more = app.buttons.matching(NSPredicate(format: "label CONTAINS[c] 'Increment'")).firstMatch
        let place = text("Scale the cake").frame.minY
        more.tap()
        XCTAssertTrue(text("1430 g").waitForExistence(timeout: 5))
        XCTAssertEqual(text("Scale the cake").frame.minY, place, accuracy: 1)
        XCTAssertFalse(button("Stop reply").exists)
        shoot("calculator-29")
        send("Hello")
        waitForReply()
        XCTAssertTrue(text("1430 g").exists)
    }

    func testLongReplyStaysInPlaceWhenItEnds() {
        send("Scale the cake to 28")
        waitForReply()
        send("Tell me a story")
        XCTAssertTrue(text("Paragraph 12.").waitForExistence(timeout: 30))
        XCTAssertTrue(button("Stop reply").exists)
        let question = text("Tell me a story")
        let before = question.frame.minY
        waitUntilDone()
        sleep(1)
        shoot("long-reply-end")
        XCTAssertEqual(question.frame.minY, before, accuracy: 2)
    }

    private func waitUntilDone() {
        XCTAssertTrue(button("Stop reply").waitForNonExistence(timeout: 60))
    }
}
