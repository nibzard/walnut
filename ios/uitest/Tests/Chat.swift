import XCTest

final class Chat: WalnutCase {
    func testReplyReadsWell() {
        XCTAssertTrue(title("Gizmo").waitForExistence(timeout: 20))
        shoot("empty")
        send("Pancakes for two")
        XCTAssertTrue(button("Stop reply").waitForExistence(timeout: 10))
        shoot("thinking")
        waitForReply()
        XCTAssertTrue(text("Flour").waitForExistence(timeout: 5))
        for raw in ["| ---", "```", "> Tip", "## Fluffy"] {
            XCTAssertFalse(text(raw).exists, raw)
        }
        XCTAssertLessThan(text("Pancakes for two").frame.minY, app.frame.height * 0.3)
        shoot("reply-top")
        composer.tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
        sleep(1)
        shoot("keyboard")
        XCTAssertGreaterThanOrEqual(composer.frame.minY - title("Gizmo").frame.maxY, 370)
        let last = text("vegan version")
        XCTAssertTrue(last.isHittable)
        XCTAssertLessThan(last.frame.maxY, composer.frame.minY)
        let before = last.frame.minY
        swipePage(from: CGVector(dx: 0.5, dy: 0.25), to: CGVector(dx: 0.5, dy: 0.4))
        XCTAssertGreaterThan(last.frame.minY, before + 60)
    }

    func testReplyDoesNotMoveWhileReading() {
        send("Tell me a story")
        XCTAssertTrue(text("Paragraph 3.").waitForExistence(timeout: 20))
        let before = text("Paragraph 2.").frame.minY
        sleep(4)
        XCTAssertEqual(text("Paragraph 2.").frame.minY, before, accuracy: 1)
        XCTAssertTrue(button("Jump to the newest").waitForExistence(timeout: 5))
        shoot("story")
        waitForReply()
        button("Jump to the newest").tap()
        XCTAssertTrue(text("Paragraph 39.").waitForExistence(timeout: 5))
        XCTAssertTrue(button("Jump to the newest").waitForNonExistence(timeout: 5))
        shoot("story-end")
    }
}
