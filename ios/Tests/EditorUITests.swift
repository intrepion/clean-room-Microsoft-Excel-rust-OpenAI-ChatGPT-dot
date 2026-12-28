import XCTest

final class EditorUITests: XCTestCase {
    @MainActor
    func testFormulaAndLocalPersistence() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test", "--reset-ui-test"]
        app.launch()
        let formula = app.textFields["formula"]
        XCTAssertTrue(formula.waitForExistence(timeout: 10))
        formula.tap()
        formula.typeText("7")
        app.buttons["Apply"].tap()
        app.buttons["cell-B1"].tap()
        formula.tap()
        formula.typeText("=A1*3")
        app.buttons["Apply"].tap()
        XCTAssertEqual(app.buttons["cell-B1"].value as? String, "21")
        app.terminate()
        app.launchArguments = ["--ui-test"]
        app.launch()
        XCTAssertTrue(app.buttons["cell-B1"].waitForExistence(timeout: 10))
        XCTAssertEqual(app.buttons["cell-B1"].value as? String, "21")
        app.buttons["cell-B1"].tap()
        XCTAssertEqual(formula.value as? String, "=A1*3")
        let address = app.textFields["address"]
        address.tap()
        address.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 2) + "XFD1048576")
        app.buttons["Go"].tap()
        XCTAssertEqual(address.value as? String, "XFD1048576")
    }
}
