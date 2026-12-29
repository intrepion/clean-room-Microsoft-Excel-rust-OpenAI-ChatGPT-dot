"""Optional independent check of the original service-analysis XLSX in Calc.

Pass a new private directory containing service.xlsx created by interop service.
Requires local LibreOffice and its Python UNO binding, not application dependencies.
"""
import pathlib
import subprocess
import sys
import time
import uuid
import zipfile
import xml.etree.ElementTree as ET
import uno
from com.sun.star.beans import PropertyValue

def prop(name, value):
    p = PropertyValue()
    p.Name, p.Value = name, value
    return p

root = pathlib.Path(sys.argv[1]).resolve()
name = "cw" + uuid.uuid4().hex
office = subprocess.Popen(
    ["libreoffice", "-env:UserInstallation=" + (root / "profile").as_uri(),
     "--headless", f"--accept=pipe,name={name};urp;StarOffice.ComponentContext",
     "--norestore", "--nodefault"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL
)
try:
    local = uno.getComponentContext()
    resolver = local.ServiceManager.createInstanceWithContext("com.sun.star.bridge.UnoUrlResolver", local)
    for _ in range(50):
        try:
            ctx = resolver.resolve(f"uno:pipe,name={name};urp;StarOffice.ComponentContext")
            break
        except Exception:
            time.sleep(.2)
    else:
        raise RuntimeError("UNO endpoint unavailable")
    desktop = ctx.ServiceManager.createInstanceWithContext("com.sun.star.frame.Desktop", ctx)
    doc = desktop.loadComponentFromURL(
        (root / "service.xlsx").as_uri(), "_blank", 0,
        (prop("Hidden", True), prop("ReadOnly", False), prop("UpdateDocMode", 0))
    )
    sheets = doc.getSheets()
    overview = sheets.getByName("Overview")
    tickets = sheets.getByName("Tickets")
    def check(addr, expected):
        cell = overview.getCellRangeByName(addr)
        assert cell.getError() == 0, (addr, cell.getError(), cell.getFormula())
        actual = cell.getString() if isinstance(expected, str) else cell.getValue()
        assert actual == expected, (addr, actual, expected)
        return actual
    doc.calculateAll()
    before = {addr: check(addr, value) for addr,value in {
        "B4":7, "B5":2, "B6":12, "B7":11.9, "B8":7.5, "B9":0.237,
        "B10":4, "B11":46034, "B12":"Watch", "B17":3, "C17":3, "B18":6, "C18":0,
    }.items()}
    assert len(overview.getCharts().getElementNames())==2
    print("Calc recalculated", before)
    overview.getCellRangeByName("B2").setString("South")
    tickets.getCellRangeByName("C3").setValue(15)
    doc.calculateAll()
    after = {addr: check(addr, value) for addr,value in {"B4":10,"B5":5,"B6":15,"B12":"Review"}.items()}
    print("Calc changed", after)
    doc.storeAsURL((root/"resaved.xlsx").as_uri(),
                   (prop("FilterName","Calc MS Excel 2007 XML"),prop("Overwrite",True)))
    doc.close(True)
    desktop.terminate()
    with zipfile.ZipFile(root/"resaved.xlsx") as z:
        namespace = {"c":"http://schemas.openxmlformats.org/drawingml/2006/chart"}
        modes = []
        for part in z.namelist():
            if part.startswith("xl/charts/chart") and part.endswith(".xml"):
                xml = ET.fromstring(z.read(part))
                for chart in xml.findall(".//c:barChart", namespace):
                    modes.append((chart.find("c:barDir",namespace).attrib["val"],
                                  chart.find("c:grouping",namespace).attrib["val"]))
        assert sorted(modes)==[("bar","stacked"),("col","stacked")], modes
        print("Calc resaved stacked chart modes", modes)
finally:
    try:
        office.wait(timeout=10)
    except subprocess.TimeoutExpired:
        office.terminate()
        office.wait()
