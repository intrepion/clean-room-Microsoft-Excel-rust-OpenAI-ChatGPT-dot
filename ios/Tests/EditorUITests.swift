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

    // Dedicated preview capture: the app code and bridge are unchanged.
    @MainActor
    func testPreviewScreens() {
        let app = XCUIApplication()
        app.launchArguments = ["--ui-test", "--reset-ui-test"]
        app.launch()
        let formula = app.textFields["formula"]
        XCTAssertTrue(formula.waitForExistence(timeout: 10))
        func capture(_ name: String) {
            let image = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
            image.name = name
            image.lifetime = .keepAlways
            add(image)
        }
        capture("01-blank-workbook")
        for (address, value) in [("A1", "Item"), ("B1", "Amount"), ("A2", "Books"), ("B2", "12"), ("A3", "Supplies"), ("B3", "8"), ("A4", "Total"), ("B4", "=SUM(B2:B3)")] {
            app.buttons["cell-\(address)"].tap()
            formula.tap()
            formula.typeText(value)
            app.buttons["Apply"].tap()
        }
        XCTAssertEqual(app.buttons["cell-B4"].value as? String, "20")
        XCTAssertEqual(formula.value as? String, "=SUM(B2:B3)")
        capture("02-sample-workbook")
        formula.tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 10))
        capture("03-formula-editing")
        app.buttons["Apply"].tap()
        app.buttons["Workbook"].tap()
        XCTAssertTrue(app.buttons["Export workbook"].waitForExistence(timeout: 5))
        capture("04-workbook-menu")
    }

}
