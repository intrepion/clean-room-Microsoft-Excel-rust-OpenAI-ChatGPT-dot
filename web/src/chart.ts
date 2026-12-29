export type ChartSeries = { name: string; values: (number | null)[] };
export type StackedChart = {unit:number;min:number;max:number;segments:([number,number]|null)[][]};
type ChartScale={unit:number;min:number;max:number};
export type ChartData = { labels: string[]; x: (number | null)[]; series: ChartSeries[]; stack?:StackedChart|null;combo?:[ChartScale,ChartScale]|null;trends?:([number,number]|null)[] };
export type ChartSnapshot = {
  index: number; kind: number; title: string; range: [number, number, number, number];
  data: ChartData | null;
};
export const chartKinds = ['Column', 'Bar', 'Line', 'Pie', 'Scatter', 'Area', 'Stacked Column', 'Stacked Bar', 'Combo (secondary axis)', 'Linear trendline', 'Histogram', 'Sparkline'] as const;
const palette = ['#176f61','#d97732','#4369ad','#a34c80','#887126','#50a5a4','#844c39','#6579a0','#4a863e','#b24c4c','#7764a5','#3388ac','#bf9d37','#587a69','#873b70','#46566c'];
const NS = 'http://www.w3.org/2000/svg';
const W=720,H=330,L=80,R=24,T=24,B=64,PW=W-L-R,PH=H-T-B;
const fmt = (n:number) => new Intl.NumberFormat('en-US',{maximumSignificantDigits:5}).format(n);
function svg<K extends keyof SVGElementTagNameMap>(kind:K,attrs:Record<string,string|number>={},text?:string){
  const el=document.createElementNS(NS,kind);
  for(const [key,value] of Object.entries(attrs))el.setAttribute(key,String(value));
  if(text!==undefined)el.textContent=text;return el;
}
function mark(el:SVGElement,title:string){el.append(svg('title',{},title));return el;}
function label(text:string,max=22){const chars=Array.from(text);return chars.length>max?chars.slice(0,max-1).join('')+'…':text;}
function numberRange(values:number[],includeZero:boolean){
  if(includeZero)values=[...values,0];
  if(!values.length)values=[0,1];
  const magnitude=Math.max(1,...values.map(Math.abs));
  let min=Math.min(...values)/magnitude,max=Math.max(...values)/magnitude;
  if(min===max){min=Math.max(-1,min-0.5);max=Math.min(1,max+0.5);}
  return {at:(v:number)=>(v/magnitude-min)/(max-min),tick:(fraction:number)=>(min+(max-min)*fraction)*magnitude};
}
function emptyPlot(svgEl:SVGSVGElement,message:string){svgEl.append(svg('text',{x:W/2,y:H/2,'text-anchor':'middle',fill:'#52655e','font-size':16},message));}
function legend(figure:HTMLElement,entries:{name:string;color:string}[]){
  const list=document.createElement('ul');list.className='chart-legend';
  for(const {name,color} of entries){const li=document.createElement('li'),swatch=document.createElement('span');swatch.style.backgroundColor=color;li.append(swatch,document.createTextNode(name));list.append(li);}
  figure.append(list);
}
function dataTable(data:ChartData){
  const details=document.createElement('details');const summary=document.createElement('summary');summary.textContent='View chart data';details.append(summary);
  details.addEventListener('toggle',()=>{
    if(!details.open||details.querySelector('table'))return;
    const table=document.createElement('table');table.className='chart-data-table';
    const header=table.createTHead().insertRow();
    for(const value of ['Category',...data.series.map(s=>s.name||'Series')]){const th=document.createElement('th');th.scope='col';th.textContent=value;header.append(th);}
    const body=table.createTBody();
    for(let i=0;i<data.labels.length;i++){const tr=body.insertRow();tr.insertCell().textContent=data.labels[i];for(const series of data.series){const n=series.values[i];tr.insertCell().textContent=n===null?'—':fmt(n);}}
    details.append(table);
  });
  return details;
}
function drawCartesian(el:SVGSVGElement,data:ChartData,kind:number){
  const scatter=kind===4,horizontal=kind===1||kind===7,stacked=kind===6||kind===7,grouped=kind===0||kind===10||horizontal||stacked,area=kind===5;
  const stack=stacked?data.stack:null;
  if(stacked&&!stack){emptyPlot(el,'Stacked data is unavailable.');return;}
  const points=data.series.flatMap(s=>s.values.filter((n):n is number=>n!==null));
  if(kind===9)for(const trend of data.trends??[])if(trend)points.push(...trend);
  const xPoints=data.x.filter((n):n is number=>n!==null);
  if(!points.length||(scatter&&!xPoints.length)){emptyPlot(el,'No numeric data to plot.');return;}
  const scale=numberRange(points,grouped||area),xScale=numberRange(xPoints,false);
  const count=Math.max(1,data.labels.length),nSeries=Math.max(1,data.series.length);
  const stackAt=(v:number)=>stack?(v-stack.min)/(stack.max-stack.min):0;
  const zero=stack?stackAt(0):scale.at(0);
  const x=(v:number)=>L+v*PW,y=(v:number)=>T+(1-v)*PH;
  for(let i=0;i<=4;i++){
    const f=i/4,normalized=stack?stack.min+(stack.max-stack.min)*f:0;
    const raw=stack?normalized*stack.unit:scale.tick(f);
    const tick=Number.isFinite(raw)?fmt(raw):fmt(normalized)+' × '+fmt(stack!.unit);
    if(horizontal){el.append(svg('line',{x1:x(f),x2:x(f),y1:T,y2:T+PH,stroke:'#d5e1db'}),svg('text',{x:x(f),y:T+PH+20,'text-anchor':'middle','font-size':12,fill:'#4d6057'},tick));}
    else{el.append(svg('line',{x1:L,x2:L+PW,y1:y(f),y2:y(f),stroke:'#d5e1db'}),svg('text',{x:L-8,y:y(f)+4,'text-anchor':'end','font-size':12,fill:'#4d6057'},tick));}
    if(scatter)el.append(svg('text',{x:x(f),y:T+PH+20,'text-anchor':'middle','font-size':12,fill:'#4d6057'},fmt(xScale.tick(f))));
  }
  const step=Math.max(1,Math.ceil(count/(horizontal?8:7)));
  if(!scatter)for(let i=0;i<count;i++){
    if(i%step!==0&&i!==count-1)continue;
    if(horizontal)el.append(svg('text',{x:L-8,y:T+(i+.5)*PH/count+4,'text-anchor':'end','font-size':12,fill:'#4d6057'},label(data.labels[i],12)));
    else el.append(svg('text',{x:L+(i+.5)*PW/count,y:T+PH+20,'text-anchor':'middle','font-size':12,fill:'#4d6057'},label(data.labels[i],13)));
  }
  if(grouped){
    const base=horizontal?x(zero):y(zero);
    el.append(horizontal?svg('line',{x1:base,x2:base,y1:T,y2:T+PH,stroke:'#7c9187'}):svg('line',{x1:L,x2:L+PW,y1:base,y2:base,stroke:'#7c9187'}));
    data.series.forEach((series,j)=>series.values.forEach((value,i)=>{
      if(value===null)return;
      const segment=stack?.segments[j]?.[i];
      if(stacked&&(!segment||segment[0]===segment[1]))return;
      const color=palette[j%palette.length],size=(horizontal?PH:PW)/count*.78/(stacked?1:nSeries);
      const position=(horizontal?T:L)+(i+.11)*(horizontal?PH:PW)/count+(stacked?0:j*size);
      const start=segment?(horizontal?x(stackAt(segment[0])):y(stackAt(segment[0]))):base;
      const endpoint=segment?(horizontal?x(stackAt(segment[1])):y(stackAt(segment[1]))):(horizontal?x(scale.at(value)):y(scale.at(value)));
      const attrs=horizontal?{x:Math.min(start,endpoint),y:position,width:Math.max(.6,Math.abs(endpoint-start)),height:Math.max(.6,size-1)}:{x:position,y:Math.min(start,endpoint),width:Math.max(.6,size-1),height:Math.max(.6,Math.abs(endpoint-start))};
      const marks=segment?{'data-stack-start':String(segment[0]),'data-stack-end':String(segment[1])}:{};
      el.append(mark(svg('rect',{...attrs,...marks,fill:color,'data-value':value}),data.labels[i]+' · '+series.name+': '+fmt(value)));
    }));
  }else data.series.forEach((series,j)=>{
    let path='',connected=false,prior:[number,number]|null=null;const color=palette[j%palette.length];
    series.values.forEach((value,i)=>{
      const xv=scatter?data.x[i]:null;if(value===null||(scatter&&xv===null)){connected=false;prior=null;return;}
      const px=scatter?x(xScale.at(xv!)):L+(i+.5)*PW/count,py=y(scale.at(value));
      if(area&&prior)el.prepend(svg('path',{d:'M '+prior[0]+' '+y(zero)+' L '+prior[0]+' '+prior[1]+' L '+px+' '+py+' L '+px+' '+y(zero)+' Z',fill:color,'fill-rule':'evenodd','fill-opacity':0.35,'data-area':'true'}));
      prior=[px,py];
      if(!scatter){path+=(connected?'L':'M')+px+' '+py+' ';connected=true;}
      el.append(mark(svg('circle',{cx:px,cy:py,r:scatter?4:3.2,fill:color,'data-value':value}),data.labels[i]+' · '+series.name+': '+fmt(value)));
    });
    if(path)el.prepend(svg('path',{d:path,fill:'none',stroke:color,'stroke-width':2.5,'stroke-linejoin':'round'}));
    const trend=kind===9?data.trends?.[j]:null;if(trend)el.append(svg('line',{x1:L+.5*PW/count,x2:L+(count-.5)*PW/count,y1:y(scale.at(trend[0])),y2:y(scale.at(trend[1])),stroke:color,'stroke-width':2,'stroke-dasharray':'6 4','data-trendline':'true'}));
  });
}
function drawCombo(el:SVGSVGElement,data:ChartData){
  const scales=data.combo;if(!scales){emptyPlot(el,'Combo requires numeric data on both axes.');return;}
  const right=W-80,width=right-L,count=Math.max(1,data.labels.length),at=(s:ChartScale,v:number)=>(v/s.unit-s.min)/(s.max-s.min),y=(n:number)=>T+(1-n)*PH,x=(i:number)=>L+(i+.5)*width/count;
  for(let i=0;i<=4;i++){const f=i/4;el.append(svg('line',{x1:L,x2:right,y1:y(f),y2:y(f),stroke:'#d5e1db'}));for(const [j,s] of scales.entries()){const tick=(s.min+f*(s.max-s.min))*s.unit;el.append(svg('text',{x:j?right+8:L-8,y:y(f)+4,'text-anchor':j?'start':'end','font-size':12,fill:palette[j]},fmt(tick)));}}
  el.append(svg('text',{x:L,y:14,'font-size':12,fill:palette[0]},'Primary'),svg('text',{x:right,y:14,'text-anchor':'end','font-size':12,fill:palette[1]},'Secondary'));
  data.series.forEach((series,j)=>{const scale=scales[j?1:0],color=palette[j%palette.length];let path='',connected=false;
    series.values.forEach((v,i)=>{if(v===null){connected=false;return;}const px=x(i),py=y(at(scale,v));if(j===0){const base=y(at(scale,0)),w=width/count*.62;el.append(mark(svg('rect',{x:px-w/2,y:Math.min(base,py),width:w,height:Math.max(.5,Math.abs(base-py)),fill:color,'data-primary':'true','data-value':v}),series.name+': '+fmt(v)));}else{path+=(connected?'L':'M')+px+' '+py+' ';connected=true;el.append(mark(svg('circle',{cx:px,cy:py,r:3.2,fill:color,'data-secondary':'true','data-value':v}),series.name+': '+fmt(v)));}});
    if(path)el.append(svg('path',{d:path,fill:'none',stroke:color,'stroke-width':2.5,'data-secondary-line':'true'}));});
  data.labels.forEach((v,i)=>{if(i%Math.max(1,Math.ceil(count/7))===0)el.append(svg('text',{x:x(i),y:T+PH+20,'text-anchor':'middle','font-size':12,fill:'#4d6057'},label(v,13)));});
}
export function sparkline(data:ChartData,title:string){
 const el=svg('svg',{viewBox:'0 0 120 24',role:'img','aria-label':title||'Sparkline','data-sparkline':'true'}),values=data.series[0]?.values??[];
 const nums=values.filter((v):v is number=>v!==null);if(!nums.length)return el;const scale=numberRange(nums,false);let path='',connected=false;
 values.forEach((v,i)=>{if(v===null){connected=false;return;}const x=3+i*114/Math.max(1,values.length-1),y=21-scale.at(v)*18;path+=(connected?'L':'M')+x+' '+y+' ';connected=true;el.append(svg('circle',{cx:x,cy:y,r:1.8,fill:palette[0]}));});el.append(svg('path',{d:path,fill:'none',stroke:palette[0],'stroke-width':1.4}));return el;
}
function drawPie(el:SVGSVGElement,data:ChartData){
  const values=data.series[0]?.values??[];
  if(values.some(n=>n!==null&&n<0)){emptyPlot(el,'Pie charts require non-negative values.');return;}
  const scale=Math.max(1,...values.map(n=>n??0));const total=values.reduce<number>((sum,n)=>sum+(n??0)/scale,0);
  if(!total){emptyPlot(el,'No positive values to plot.');return;}
  let angle=-Math.PI/2;const cx=W/2,cy=H/2,r=124;
  values.forEach((value,i)=>{
    if(value===null||value<=0)return;
    const part=(value/scale)/total,stop=angle+Math.PI*2*part,color=palette[i%palette.length];
    const tooltip=data.labels[i]+': '+fmt(value)+' ('+fmt(part*100)+'%)';
    if(part>=1-1e-12)el.append(mark(svg('circle',{cx,cy,r,fill:color,'data-value':value}),tooltip));
    else{
      const x1=cx+Math.cos(angle)*r,y1=cy+Math.sin(angle)*r,x2=cx+Math.cos(stop)*r,y2=cy+Math.sin(stop)*r;
      el.append(mark(svg('path',{d:`M ${cx} ${cy} L ${x1} ${y1} A ${r} ${r} 0 ${part>.5?1:0} 1 ${x2} ${y2} Z`,fill:color,stroke:'#fff','stroke-width':1.4,'data-value':value}),tooltip));
    }angle=stop;
  });
}
export function chartCard(chart:ChartSnapshot,rangeLabel:string,edit:()=>void){
  const article=document.createElement('article');article.className='chart-card';article.dataset.chart=String(chart.index);article.dataset.kind=String(chart.kind);
  const header=document.createElement('header'),heading=document.createElement('h3'),meta=document.createElement('span'),button=document.createElement('button');
  heading.textContent=chart.title||chartKinds[chart.kind]+' chart';meta.textContent=chartKinds[chart.kind]+' · '+rangeLabel;
  button.type='button';button.textContent='Edit chart';button.addEventListener('click',edit);header.append(heading,meta,button);article.append(header);
  const plot=svg('svg',{viewBox:`0 0 ${W} ${H}`,role:'img','aria-label':heading.textContent+' ('+chartKinds[chart.kind]+' chart)'});
  article.append(plot);
  if(!chart.data){emptyPlot(plot,'Chart data unavailable: calculation limit.');return article;}
  if(chart.kind===11){plot.replaceWith(sparkline(chart.data,chart.title));article.classList.add('sparkline-card');}
  else if(chart.kind===8){drawCombo(plot,chart.data);legend(article,chart.data.series.map((s,i)=>({name:(s.name||'Series '+(i+1))+(i===0?' (primary)':' (secondary)'),color:palette[i%palette.length]})));}
  else if(chart.kind===3){
    drawPie(plot,chart.data);
    legend(article,chart.data.labels.slice(0,40).map((name,i)=>({name:name||'Category '+(i+1),color:palette[i%palette.length]})));
    if(chart.data.series.length>1){const note=document.createElement('p');note.className='chart-note';note.textContent='Pie charts use the first numeric series.';article.append(note);}
  }else{
    drawCartesian(plot,chart.data,chart.kind);
    legend(article,chart.data.series.map((s,i)=>({name:s.name||'Series '+(i+1),color:palette[i%palette.length]})));
  }
  article.append(dataTable(chart.data));return article;
}
