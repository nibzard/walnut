import XCTest

final class Scroll: WalnutCase {
    private func openLongChat() {
        XCTAssertTrue(text("Answer 60").waitForExistence(timeout: 20))
    }

    private func flickDown() {
        swipePage(from: CGVector(dx: 0.5, dy: 0.3), to: CGVector(dx: 0.5, dy: 0.75))
    }

    private func jump() {
        app.buttons["Jump to the newest message"].coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
    }

    func testJumpWorksFromFarAway() {
        openLongChat()
        let button = app.buttons["Jump to the newest message"]
        for flicks in [2, 6, 3, 5, 4] {
            for _ in 0..<flicks { flickDown() }
            XCTAssertTrue(button.waitForExistence(timeout: 3), "\(flicks) flicks")
            jump()
            sleep(2)
            XCTAssertFalse(button.exists, "\(flicks) flicks")
            XCTAssertTrue(isVisible("Cactus"), "\(flicks) flicks")
            XCTAssertLessThan(text("Answer 60").frame.maxY, composer.frame.minY)
        }
        shoot("after-jump")
    }

    func testStatusBarScrollsUp() {
        openLongChat()
        app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: app.frame.midX, dy: 8)).tap()
        sleep(3)
        XCTAssertTrue(isVisible("Question -199"))
        XCTAssertTrue(app.buttons["Jump to the newest message"].exists)
        shoot("status-bar")
    }

    func testJumpWorksWhileScrolling() {
        openLongChat()
        for round in 0..<8 {
            flickDown()
            flickDown()
            let button = app.buttons["Jump to the newest message"]
            XCTAssertTrue(button.waitForExistence(timeout: 3), "round \(round)")
            let spot = app.coordinate(withNormalizedOffset: .zero)
                .withOffset(CGVector(dx: button.frame.midX, dy: button.frame.midY))
            withoutWaiting {
                flickDown()
                spot.tap()
            }
            sleep(2)
            XCTAssertFalse(button.exists, "round \(round)")
            XCTAssertTrue(text("Answer 60").isHittable, "round \(round)")
        }
    }

    func testScrollBarDrags() {
        openLongChat()
        withoutWaiting {
            flickDown()
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.99, dy: 0.86)).press(
                forDuration: 0.6,
                thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.99, dy: 0.2)),
                withVelocity: .slow,
                thenHoldForDuration: 0.3
            )
        }
        shoot("scroll-bar")
        XCTAssertFalse(text("Answer 5").exists, "the bar did not move the chat far")
        XCTAssertTrue(title("Gizmo").exists)
    }

    func testSentMessageKeepsConversation() {
        openLongChat()
        send("Dragon name")
        XCTAssertTrue(button("Stop reply").waitForExistence(timeout: 5))
        sleep(1)
        shoot("sent")
        let sent = app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'Dragon name'"))
            .allElementsBoundByIndex.map(\.frame.minY).max() ?? 0
        XCTAssertTrue(text("Answer 60").isHittable)
        XCTAssertGreaterThan(sent, app.frame.height * 0.5)
        waitForEnd()
        XCTAssertTrue(text("The dragon is called Fig").isHittable)
        XCTAssertTrue(text("Answer 60").isHittable)
        shoot("replied")
    }

    func testReplyStaysInViewWhenCovered() {
        openLongChat()
        let arrow = app.buttons["Jump to the newest message"]
        let covers: [(String, () -> Void, () -> Void)] = [
            ("sheet", { self.openSheet() }, { self.app.buttons["Done"].firstMatch.tap() }),
            ("home", { XCUIDevice.shared.press(.home) }, { self.app.activate() }),
            ("files", {
                self.openSheet()
                self.app.swipeUp()
                self.app.buttons["sheet-open-file"].tap()
            }, { self.app.buttons["Cancel"].firstMatch.tap() })
        ]
        for (name, cover, uncover) in covers {
            send("Dragon name")
            cover()
            sleep(8)
            uncover()
            sleep(2)
            shoot("after-\(name)")
            XCTAssertTrue(isVisible("The dragon is called Fig"), name)
            XCTAssertFalse(arrow.exists, name)
        }
    }

    func testTallViewStaysUnderTheFinger() {
        openLongChat()
        for _ in 0..<2 {
            send("Show my shells")
            XCTAssertTrue(button("Stop reply").waitForExistence(timeout: 5))
            waitForEnd()
        }
        let add = button("Add a shell")
        for _ in 0..<8 where !add.isHittable {
            swipePage(from: CGVector(dx: 0.97, dy: 0.7), to: CGVector(dx: 0.97, dy: 0.3))
        }
        XCTAssertTrue(add.isHittable)
        sleep(1)
        let start = add.frame.minY
        for round in 0..<3 {
            for (from, to) in [(0.4, 0.5), (0.5, 0.4)] {
                app.coordinate(withNormalizedOffset: CGVector(dx: 0.97, dy: from)).press(
                    forDuration: 0.02,
                    thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.97, dy: to)),
                    withVelocity: .slow,
                    thenHoldForDuration: 0.2
                )
                XCTAssertEqual(add.frame.minY, start, accuracy: 150, "round \(round)")
            }
        }
        flickDown()
        flickDown()
        jump()
        sleep(2)
        XCTAssertEqual(add.frame.minY, start, accuracy: 20)
    }

    func testReadingBackWhileReplying() {
        openLongChat()
        send("Tell me a story")
        XCTAssertTrue(text("Paragraph 1.").waitForExistence(timeout: 20))
        withoutWaiting {
            flickDown()
            flickDown()
        }
        sleep(3)
        let heading = app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'Question'")).firstMatch
        let before = heading.frame.minY
        sleep(3)
        XCTAssertEqual(heading.frame.minY, before, accuracy: 1)
        let arrow = app.buttons["Jump to the newest message"]
        XCTAssertEqual(arrow.value as? String ?? "", "")
        button("Stop reply").tap()
        waitForEnd()
        sleep(1)
        XCTAssertEqual(arrow.value as? String, "New reply")
        shoot("new-reply")
        arrow.tap()
        XCTAssertTrue(arrow.waitForNonExistence(timeout: 5))
    }

    private func waitForEnd() {
        XCTAssertTrue(button("Stop reply").waitForNonExistence(timeout: 60))
    }
}
