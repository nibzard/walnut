import XCTest

class WalnutCase: XCTestCase {
    let app = XCUIApplication(bundleIdentifier: "fyi.aor.walnut")

    var environment: [String: String] { [:] }

    override func setUp() {
        continueAfterFailure = false
        app.launchEnvironment = environment
        app.launch()
    }

    override func tearDown() {
        shoot("end")
    }

    func shoot(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    func button(_ text: String) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "label CONTAINS[c] %@", text)).firstMatch
    }

    func text(_ text: String) -> XCUIElement {
        app.staticTexts.matching(NSPredicate(format: "label CONTAINS[c] %@", text)).firstMatch
    }

    func title(_ name: String) -> XCUIElement {
        app.navigationBars.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", name)).firstMatch
    }

    var composer: XCUIElement {
        app.descendants(matching: .any)["composer"].firstMatch
    }

    func type(_ text: String) {
        XCTAssertTrue(composer.waitForExistence(timeout: 20))
        XCTAssertTrue(composer.wait(for: \.isEnabled, toEqual: true, timeout: 5))
        composer.tap()
        composer.typeText(text)
    }

    func send(_ text: String) {
        type(text)
        button("Send to").tap()
    }

    func waitForReply() {
        XCTAssertTrue(button("Stop reply").waitForExistence(timeout: 10))
        XCTAssertTrue(button("Stop reply").waitForNonExistence(timeout: 60))
    }

    func openSheet() {
        XCTAssertTrue(app.navigationBars.buttons["Chats"].waitForExistence(timeout: 20))
        let current = title("Hazel").exists ? title("Hazel") : title("Gizmo")
        current.tap()
        XCTAssertTrue(app.buttons["sheet-hatch"].waitForExistence(timeout: 5))
    }

    func hatchHazel() {
        openSheet()
        app.buttons["sheet-hatch"].tap()
        XCTAssertTrue(app.buttons["Hazel"].waitForExistence(timeout: 5))
        app.buttons["Hazel"].tap()
        XCTAssertTrue(app.buttons["Hatch Hazel"].waitForExistence(timeout: 5))
    }

    func swipePage(from start: CGVector, to end: CGVector) {
        app.coordinate(withNormalizedOffset: start)
            .press(forDuration: 0.02, thenDragTo: app.coordinate(withNormalizedOffset: end), withVelocity: .fast, thenHoldForDuration: 0)
    }
}
