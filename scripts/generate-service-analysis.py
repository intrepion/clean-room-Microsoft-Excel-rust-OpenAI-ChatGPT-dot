"""Original deterministic fictional service operations report; no customer data."""
import json
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
header=[1,0,14,0xffffff,0x236751,0,0]
title=[1,0,22,0xffffff,0x163842,0,0]
input_style=[0,0,14,0x163842,0xe2f3ee,0,0]
date=[0,0,14,0x213a37,0x1000000,0,4]
tickets=[[c+"1",v] for c,v in zip("ABCDEFG",["Region","Team","Hours","Target","Status","Opened","Deviation"])]
for i in range(12):
    row=i+2
    region="North" if i%2==0 else "South"
    tickets += [[f"A{row}",region],[f"B{row}","Support" if i%3==0 else "Operations"],
      [f"C{row}",str(i+2)],[f"D{row}",str(6+i%3)],[f"E{row}","Open" if i%4==0 else "Closed"],
      [f"F{row}",f"=DATE(2026,1,{i+5})"],[f"G{row}",f"=C{row}-D{row}"]]
d=[["A1","Service performance report"],["A2","Selected region"],["B2","North"],
   ["A4","Average hours"],["B4",'=AVERAGEIFS(Tickets!C2:C13,Tickets!A2:A13,B2)'],
   ["A5","Fastest hours"],["B5",'=MINIFS(Tickets!C2:C13,Tickets!A2:A13,B2)'],
   ["A6","Slowest hours"],["B6",'=MAXIFS(Tickets!C2:C13,Tickets!A2:A13,B2)'],
   ["A7","90th percentile"],["B7",'=ROUND(PERCENTILE.INC(Tickets!C2:C13,0.9),2)'],
   ["A8","Median hours"],["B8",'=QUARTILE.INC(Tickets!C2:C13,2)'],
   ["A9","Target correlation"],["B9",'=ROUND(CORREL(Tickets!C2:C13,Tickets!D2:D13),3)'],
   ["A10","Working days"],["B10",'=NETWORKDAYS(DATE(2026,1,5),DATE(2026,1,9),Holidays!A2)'],
   ["A11","Next review"],["B11",'=WORKDAY(DATE(2026,1,9),1)'],
   ["A12","Service assessment"],["B12",'=IFS(B4<=6,"On target",B4<=8,"Watch",TRUE,"Review")'],
   ["A14","Change the green region or edit ticket hours; all figures are fictional."],
   ["A16","Region"],["B16","Closed"],["C16","Open"],
   ["A21","Region"],["B21","Hours above target"],["C21","Hours below target"]]
for i,region in enumerate(["North","South"],17):
    d.extend([[f"A{i}",region],[f"B{i}",f'=COUNTIFS(Tickets!A2:A13,A{i},Tickets!E2:E13,"Closed")'],
              [f"C{i}",f'=COUNTIFS(Tickets!A2:A13,A{i},Tickets!E2:E13,"Open")']])
for i,region in enumerate(["North","South"],22):
    d.extend([[f"A{i}",region],[f"B{i}",f'=SUMIFS(Tickets!G2:G13,Tickets!A2:A13,A{i},Tickets!G2:G13,">0")'],
              [f"C{i}",f'=SUMIFS(Tickets!G2:G13,Tickets!A2:A13,A{i},Tickets!G2:G13,"<0")']])
overview=dict(id=1,name="Overview",cells=d,styles=[["A1",title],["B2",input_style],["B11",date]]+[[f"{c}{row}",header] for row in (16,21) for c in "ABC"],widths=[[0,210],[1,175],[2,175],[3,130]],merges=[["A1","D1"],["A14","D14"]],validations=[["B2","B2",["North","South"]]],charts=[["A16","C18",6,"Closed and open tickets"],["A21","C23",7,"Hours above and below target"]])
data=dict(id=2,name="Tickets",cells=tickets,styles=[[c+"1",header] for c in "ABCDEFG"]+[[f"F{row}",date] for row in range(2,14)],widths=[[0,120],[1,140],[4,120],[5,120]],frozen=[1,0])
holidays=dict(id=3,name="Holidays",cells=[["A1","Holiday"],["A2","=DATE(2026,1,7)"],["B2","Fictional closure"]],styles=[["A1",header],["A2",date]],widths=[[0,150],[1,190]])
doc=dict(version=5,title="Service performance report",sheets=[overview,data,holidays])
(ROOT/"web/src/examples/service-analysis.json").write_text(json.dumps(doc,separators=(",",":"))+"\n")
