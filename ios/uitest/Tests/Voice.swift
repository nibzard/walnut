import XCTest

class VoiceCase: WalnutCase {
    var address: String { "http://127.0.0.1:38720" }

    override var environment: [String: String] {
        let runner = ProcessInfo.processInfo.environment
        return [
            "OPENAI_BASE_URL": address,
            "WALNUT_SPEECH": runner["WALNUT_SPEECH"] ?? "",
            "DYLD_INSERT_LIBRARIES": runner["WALNUT_SPEECH_LIBRARY"] ?? ""
        ]
    }

    override var arguments: [String] {
        ["-AppleLanguages", "(en-US, hr-HR, nb-NO, tlh)", "-AppleLocale", "en_HR"]
    }

    var spoken: XCUIElement { app.staticTexts["voice-text"] }

    var draft: String {
        let value = composer.value as? String ?? ""
        return value.hasPrefix("Message ") ? "" : value
    }

    func speak(until words: String) {
        XCTAssertTrue(button("Speak to").waitForExistence(timeout: 20))
        button("Speak to").tap()
        XCTAssertTrue(text(words).waitForExistence(timeout: 20))
    }

    func clearDraft() {
        XCTAssertTrue(composer.waitForExistence(timeout: 20))
        for _ in 0..<4 {
            if draft.isEmpty { return }
            composer.coordinate(withNormalizedOffset: CGVector(dx: 0.98, dy: 0.9)).tap()
            composer.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: draft.count))
        }
        XCTAssertEqual(draft, "")
    }
}

final class Voice: VoiceCase {
    override func setUp() {
        super.setUp()
        clearDraft()
    }

    func testMicrophoneKeepsTheTextForReview() {
        type("Note:")
        speak(until: "Remember that I")
        shoot("listening")
        button("Finish and keep").tap()
        XCTAssertTrue(spoken.waitForNonExistence(timeout: 15))
        XCTAssertTrue(draft.hasPrefix("Note: Remember that I"))
        XCTAssertFalse(button("Stop reply").exists)
    }

    func testSendFinishesAndSends() {
        speak(until: "Remember that I")
        button("Send to").tap()
        XCTAssertTrue(text("You: Remember that I").waitForExistence(timeout: 15))
        XCTAssertTrue(button("Stop reply").waitForNonExistence(timeout: 20))
        XCTAssertEqual(draft, "")
    }

    func testHoldSendKeepsTheTextForReview() {
        button("Send to").press(forDuration: 4)
        XCTAssertTrue(spoken.waitForNonExistence(timeout: 15))
        XCTAssertTrue(draft.hasPrefix("Remember that I"))
        XCTAssertFalse(button("Stop reply").waitForExistence(timeout: 2))
        shoot("review")
        button("Send to").tap()
        XCTAssertTrue(text("You: Remember that").waitForExistence(timeout: 15))
        XCTAssertTrue(button("Stop reply").waitForNonExistence(timeout: 20))
        XCTAssertEqual(draft, "")
    }

    func testSlideLeftCancels() {
        let send = button("Send to").coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        send.press(forDuration: 3, thenDragTo: send.withOffset(CGVector(dx: -160, dy: 0)), withVelocity: .slow, thenHoldForDuration: 0.5)
        XCTAssertTrue(spoken.waitForNonExistence(timeout: 5))
        XCTAssertEqual(draft, "")
        XCTAssertFalse(button("Stop reply").waitForExistence(timeout: 2))
        speak(until: "Remember that I")
        button("Cancel voice").tap()
        XCTAssertTrue(spoken.waitForNonExistence(timeout: 2))
        XCTAssertEqual(draft, "")
    }

    func testTapOnEmptySendDoesNothing() {
        button("Send to").tap()
        XCTAssertFalse(spoken.waitForExistence(timeout: 1))
        XCTAssertFalse(button("Stop reply").exists)
    }
}

final class VoiceDrop: VoiceCase {
    override var address: String { super.address + "/drop" }

    func testLostConnectionKeepsTheText() {
        clearDraft()
        XCTAssertTrue(button("Speak to").waitForExistence(timeout: 20))
        button("Speak to").tap()
        XCTAssertTrue(text("lost its connection").waitForExistence(timeout: 20))
        XCTAssertTrue(draft.hasPrefix("Remember that I"))
        XCTAssertFalse(button("Stop reply").exists)
        shoot("lost")
    }
}
