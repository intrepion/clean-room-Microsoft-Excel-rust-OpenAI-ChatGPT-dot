"""Optional independent synthetic XLSX refresh via local LibreOffice UNO.
Pass a new private directory containing cellweave.xlsx created by pivot_interop.
"""
import uno, subprocess, time, pathlib, uuid, sys
from com.sun.star.beans import PropertyValue
def prop(name,val):
    p=PropertyValue();p.Name=name;p.Value=val;return p
root=pathlib.Path(sys.argv[1]).resolve()
name="cw"+uuid.uuid4().hex
office=subprocess.Popen(["libreoffice","-env:UserInstallation="+(root/"profile").as_uri(),"--headless",f"--accept=pipe,name={name};urp;StarOffice.ComponentContext","--norestore","--nodefault"],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
try:
    local=uno.getComponentContext()
    resolver=local.ServiceManager.createInstanceWithContext("com.sun.star.bridge.UnoUrlResolver",local)
    for i in range(50):
        try: ctx=resolver.resolve(f"uno:pipe,name={name};urp;StarOffice.ComponentContext");break
        except Exception:time.sleep(.2)
    else:raise RuntimeError("UNO endpoint unavailable")
    desktop=ctx.ServiceManager.createInstanceWithContext("com.sun.star.frame.Desktop",ctx)
    doc=desktop.loadComponentFromURL((root/"cellweave.xlsx").as_uri(),"_blank",0,(prop("Hidden",True),prop("ReadOnly",False),prop("UpdateDocMode",0)))
    sheets=doc.getSheets();source=sheets.getByName("Source");report=sheets.getByName("Pivot 1")
    pivots=report.getDataPilotTables();print("DataPilot names",pivots.getElementNames())
    assert pivots.hasByName("Revenue")
    def totals():
        return dict((str(a),b) for a,b in report.getCellRangeByName("A1:B5").getDataArray())
    before=totals();print("before",before);assert before["West"]==52 and before["East"]==19 and (before.get("Grand Total",before.get("Total Result"))==71)
    source.getCellRangeByName("B2").setValue(20)
    pivots.getByName("Revenue").refresh()
    after=totals();print("after",after);assert after["West"]==60 and after["East"]==19 and (after.get("Grand Total",after.get("Total Result"))==79)
    doc.storeAsURL((root/"refreshed.xlsx").as_uri(),(prop("FilterName","Calc MS Excel 2007 XML"),prop("Overwrite",True)))
    doc.close(True);desktop.terminate()
finally:
    try:office.wait(timeout=10)
    except subprocess.TimeoutExpired:office.terminate();office.wait()
