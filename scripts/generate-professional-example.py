"""Generate an original synthetic operations planner, deterministic and offline."""
from pathlib import Path
import json
ROOT=Path(__file__).resolve().parents[1]
header=[1,0,14,0xffffff,0x236751,0,0]
title=[1,0,22,0xffffff,0x163842,0,0]
inputstyle=[0,0,14,0x163842,0xe2f3ee,0,0]
currency=[0,0,14,0x213a37,0x1000000,0,2]
percent=[0,0,14,0x213a37,0x1000000,0,3]
date=[0,0,14,0x213a37,0x1000000,0,4]
def sheet(id,name,cells,styles=(),widths=(),**kwargs):
    return dict(id=id,name=name,cells=list(cells),styles=list(styles),widths=list(widths),**kwargs)
def axes(heights=(),rows=(),cols=(),rg=(),cg=()):
    return dict(row_heights=list(heights),hidden_rows=list(rows),hidden_columns=list(cols),row_groups=list(rg),column_groups=list(cg))
assumptions=[
 ("A1","Planning assumptions"),("A2","Opening cash"),("B2","25000"),
 ("A3","Annual loan rate"),("B3","0.06"),("A4","Loan principal"),("B4","12000"),
 ("A5","Loan periods"),("B5","24"),("A6","Monthly rent and staff"),("B6","4200"),
 ("A7","Annual discount rate"),("B7","0.08"),("A8","Monthly loan payment"),("B8","=-PMT(B3/12,B5,B4)"),
 ("D1","Category"),("E1","Margin target"),("D2","Paper"),("E2","0.35"),("D3","Textile"),("E3","0.40"),("D4","Travel"),("E4","0.45"),
 ("A10","Green cells are inputs. Date validation uses numeric day serials.")
]
ass_styles=[("A1",title),("D1",header),("E1",header)]+[(f"B{i}",inputstyle) for i in range(2,8)]+[("B8",currency)]+[(f"E{i}",percent) for i in range(2,5)]
ass_styles=[(a, (s[:6]+[3] if a in ["B3","B7"] else s[:6]+[2] if a in ["B2","B4","B6"] else s)) for a,s in ass_styles]
ass=sheet(4,"Assumptions",assumptions,ass_styles,[(0,238),(1,135),(3,130),(4,150)],merges=[["A1","B1"],["A10","E10"]],axes=axes([(0,42)]),
  numeric_validations=[["B2","B2",1,0,1000000],["B3","B3",1,0,0.25],["B4","B4",1,0,500000],["B5","B5",0,1,360],["B6","B6",1,0,100000],["B7","B7",1,0,0.5]])
cash=[(f"{c}1",v) for c,v in zip("ABCDEFG",["Month end","Sales","Stock cost","Fixed + loan","Net cash","Running cash","Margin"])]
revenues=[9700,10400,11800,12400,13200,14300,13900,15100,16300,17100,18500,20400]
costs=[4800,5040,5600,5900,6100,6600,6500,6900,7400,7800,8100,9000]
for month,(sales,cost) in enumerate(zip(revenues,costs),1):
    i=month+1
    cash.extend([(f"A{i}",f"=EOMONTH(DATE(2027,{month},1),0)"),(f"B{i}",str(sales)),(f"C{i}",str(cost)),(f"D{i}","=Assumptions!B6+Assumptions!B8"),(f"E{i}",f"=B{i}-C{i}-D{i}"),(f"F{i}",f"=Assumptions!B2+SUM(E2:E{i})"),(f"G{i}",f"=IFERROR((B{i}-C{i})/B{i},0)")])
cash_styles=[(f"{c}1",header) for c in "ABCDEFG"]+[(f"A{i}",date) for i in range(2,14)]+[(f"{c}{i}",currency) for c in "BCDEF" for i in range(2,14)]+[(f"G{i}",percent) for i in range(2,14)]
cashsheet=sheet(2,"Cash Plan",cash,cash_styles,[(0,135),(3,145),(5,150)],frozen=[1,1],axes=axes([(0,36)],rg=[(7,12,False)]),charts=[["A1","C13",0,"Monthly sales and stock costs"]],rich_conditions=[["E2","E13",2,"",-2000,5000,0xfbe6e4,0xc6efd5],["F2","F13",3,"",0,65000,0,0x3fae96]],
  numeric_validations=[["B2","C13",1,0,1000000]])
inventory=[(f"{c}1",v) for c,v in zip("ABCDEFGHIJK",["SKU","Product","Category","Stock","Reorder at","Unit cost","Order qty","Stock value","Status","Target margin","Legacy code"])]
products=[("Pocket journal","Paper",35,20,4.5),("Desk pad","Paper",12,25,8),("Packing labels","Paper",70,40,2),("Canvas wrap","Textile",8,18,9),("Market tote","Textile",28,15,12),("Travel pouch","Textile",6,20,7),("Vacuum flask","Travel",14,25,18),("Camp cup","Travel",45,20,9),("Bottle sling","Travel",9,12,5)]
totalstock=0;reorders=0
for idx in range(36):
    name,category,stock,level,cost=products[idx%len(products)]
    variant=["Sand","Moss","Lake","Coal"][idx//9]
    stock=stock+idx//9*3;level=level+(idx//9)%2
    totalstock+=stock*cost;reorders+=stock<level
    i=idx+2
    row=[f"HP-{101+idx}",f"{name} / {variant}",category,str(stock),str(level),str(cost),f"=MAX(0,E{i}-D{i})",f"=D{i}*F{i}",f'=IF(G{i}>0,"Reorder","Ready")',f'=VLOOKUP(C{i},Assumptions!D2:E4,2,FALSE)',str(3100+idx%6)]
    inventory.extend((f"{c}{i}",v) for c,v in zip("ABCDEFGHIJK",row))
inventory_styles=[(f"{c}1",header) for c in "ABCDEFGHIJK"]+[(f"{c}{i}",currency) for c in "FH" for i in range(2,38)]+[(f"J{i}",percent) for i in range(2,38)]
stock=sheet(3,"Inventory",inventory,inventory_styles,[(0,110),(1,218),(2,120),(4,135),(7,140),(9,140)],frozen=[1,2],axes=axes([(0,36)],cols=[10],cg=[(5,7,False)]),
 numeric_validations=[["D2","E37",0,0,10000],["F2","F37",1,0,10000]],
 rich_conditions=[["I2","I37",0,"Reorder",0,1,0,0xffdfa0],["G2","G37",3,"",0,20,0,0xefbd61],["A2","A37",1,"",0,1,0,0xf3a7ae]])
dashboard=[
 ("A1","Harborlight · Operations planner"),("A3","Year-end cash"),("B3","='Cash Plan'!F13"),
 ("A4","Annual sales"),("B4","=SUM('Cash Plan'!B2:B13)"),("A5","Net present value"),("B5","=ROUND(NPV(Assumptions!B7/12,'Cash Plan'!E2:E13),2)"),
 ("A6","Sales variability"),("B6","=ROUND(STDEV.S('Cash Plan'!B2:B13),2)"),
 ("A7","Monthly loan payment"),("B7","=ROUND(Assumptions!B8,2)"),("A8","Inventory cost"),("B8","=SUM(Stock[Stock value])"),
 ("A9","Reorder SKUs"),("B9",'=COUNTIF(Stock[Status],"Reorder")'),("A10","Units to order"),("B10","=SUM(Stock[Order qty])"),
 ("A12","Start with Assumptions, then update Cash Plan and Inventory. All figures are fictional."),
 ("A14","Cash forecast"),("B14","Net cash"),("C14","Running cash")
]
for i in range(15,27):
    j=i-13
    dashboard.extend([(f"A{i}",f"='Cash Plan'!A{j}"),(f"B{i}",f"='Cash Plan'!E{j}"),(f"C{i}",f"='Cash Plan'!F{j}")])
styles=[("A1",title),("A14",header),("B14",header),("C14",header)]+[(f"B{i}",currency) for i in range(3,9)]+[(f"A{i}",date) for i in range(15,27)]+[(f"{c}{i}",currency) for c in "BC" for i in range(15,27)]
overview=sheet(1,"Overview",dashboard,styles,[(0,248),(1,155),(2,160),(3,140)],merges=[["A1","D1"],["A12","D12"]],axes=axes([(0,46),(11,46)]),
 rich_conditions=[["B15","B26",2,"",-2000,5000,0xffe7e7,0xb7e9c9]],charts=[["A14","C26",2,"Forecast cash trajectory"]])
doc=dict(version=5,title="Harborlight operations planner",sheets=[overview,cashsheet,stock,ass],tables=[dict(name="Stock",sheet=3,first="A1",last="K37",totals=False)],names=[])
path=ROOT/"web/public/examples/harborlight-planner.json"
path.write_text(json.dumps(doc,separators=(",",":"))+"\n")
print("sales",sum(revenues),"inventory",totalstock,"reorder",reorders)
