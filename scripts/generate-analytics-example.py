"""Generate synthetic deterministic analytics fixture; no external or personal data."""
import json
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
MONTHS="Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec".split()
REGIONS=["East","North","South","West"]
PRODUCTS=[("Field notebook",18,6),("Canvas pouch",24,9),("Weatherproof tote",42,18),("Travel mug",30,12),("Desk lantern",54,23),("Trail flask",36,15)]
state=0xCE11EA
def choose(n):
    global state
    state=(1664525*state+1013904223)&0xffffffff
    return (state>>8)%n
base=[0,0,14,0x213a37,0x1000000,0,0]
header=[1,0,14,0xffffff,0x236751,0,0]
currency=[0,0,14,0x213a37,0x1000000,0,2]
def sheet(id,name,cells,styles=None,widths=None,**kwargs):
    return dict(id=id,name=name,cells=cells,styles=styles or [],widths=widths or [],**kwargs)
orders=[(f"{c}1",v) for c,v in zip("ABCDEFGHIJ",["Order","Month","Region","Product","Units","Unit price","Unit cost","Revenue","Profit","Date"])]
totals={}
for i in range(2400):
    r=i+2;m=MONTHS[i//200];region=REGIONS[choose(4)];product,price,cost=PRODUCTS[choose(6)];units=1+choose(12);price+=choose(5);cost+=choose(3)
    values=[f"NS-{10001+i}",m,region,product,str(units),str(price),str(cost),f"=E{r}*F{r}",f"=H{r}-E{r}*G{r}",f"2026-{i//200+1:02}-{1+choose(28):02}"]
    orders.extend((f"{c}{r}",v) for c,v in zip("ABCDEFGHIJ",values))
    totals[(region,m)]=totals.get((region,m),0)+units*price
dashboard=[("A1","Northstar field supply · Business analytics"),("A2","Region"),("B2","West"),("D2","Orders"),("E2","=COUNTIFS(Sales[Region],SelectedRegion)"),("F2","Net revenue"),("G2","=SUMIFS(Sales[Revenue],Sales[Region],SelectedRegion)"),("A3","Change the region dropdown to update both charts. All 2,400 orders are synthetic."),("A5","Month"),("B5","Revenue"),("C5","Gross profit"),("F5","Product"),("G5","Units"),("F6","=SORT(UNIQUE(Sales[Product]))")]
for i,m in enumerate(MONTHS,6):
    dashboard.extend([(f"A{i}",m),(f"B{i}",f"=SUMIFS(Sales[Revenue],Sales[Region],SelectedRegion,Sales[Month],A{i})"),(f"C{i}",f"=SUMIFS(Sales[Profit],Sales[Region],SelectedRegion,Sales[Month],A{i})")])
for i in range(6,12):
    dashboard.append((f"G{i}",f"=SUMIFS(Sales[Units],Sales[Region],SelectedRegion,Sales[Product],F{i})"))
dashboard.extend([("A19","Total"),("B19","=SUMIFS(Sales[Revenue],Sales[Region],SelectedRegion)"),("C19","=SUMIFS(Sales[Profit],Sales[Region],SelectedRegion)"),("E19","Margin"),("G19","=LET(rev,B19,IF(rev=0,0,C19/rev))")])
styles=[(f"{c}5",header) for c in "ABCFG"]+[(f"{c}{r}",currency) for c in "BC" for r in range(6,20) if r!=18]+[("G2",currency),("G19",[0,0,14,0x213a37,0x1000000,0,3])]
dashboard_sheet=sheet(1,"Dashboard",dashboard,styles,[(0,220),(1,144),(2,144),(3,112),(4,112),(5,190),(6,144)], merges=[["A1","G1"],["A3","G3"]],validations=[["B2","B2",REGIONS]],charts=[["A5","C17",0,"Monthly revenue and profit"],["F5","G11",1,"Units by product"]],print=dict(area=["A1","G19"],paper=0,landscape=True,margins=[300]*4,gridlines=False,row_breaks=[],column_breaks=[]))
orders_sheet=sheet(2,"Transactions",orders,[(f"{c}1",header) for c in "ABCDEFGHIJ"],[(0,130),(3,190)],frozen=[1,1])
focus_sheet=sheet(3,"Region detail",[("A1","Revenue for selected region"),("A2","=FILTER(Sales[Revenue],Sales[Region]=SelectedRegion,0)"),("C1","Select region on Dashboard; array recalculates automatically.")], [("A1",header)],[(0,210),(2,400)])
doc=dict(version=4,title="Northstar field supply",sheets=[dashboard_sheet,orders_sheet,focus_sheet],names=[dict(name="SelectedRegion",scope=None,sheet=1,first="B2",last="B2")],tables=[dict(name="Sales",sheet=2,first="A1",last="J2401",totals=False)],pivots=[dict(name="Revenue by region and product",sheet=2,first="A1",last="J2401",row_group=2,column_group=3,value=7,aggregate=0,filter=None,table="Sales")])
path=ROOT/"web/public/examples/northstar-analytics.json"
path.write_text(json.dumps(doc,separators=(",",":"))+"\n")
for region in REGIONS: print(region, sum(totals.get((region,m),0) for m in MONTHS),totals.get((region,"Jan"),0))
