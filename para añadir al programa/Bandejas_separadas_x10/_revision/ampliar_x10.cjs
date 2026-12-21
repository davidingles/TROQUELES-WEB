const fs=require('fs'),path=require('path'),crypto=require('crypto');
const source=path.resolve('Bandejas_separadas'),out=path.resolve('Bandejas_separadas_x10'),factor=10;
const numberPattern=/[-+]?(?:\d*\.\d+|\d+\.?\d*)(?:[eE][-+]?\d+)?/g;
const numericList=value=>value.replace(numberPattern,n=>String(Number(n)*factor));
function scalePath(value){
 const tokens=value.match(/[a-df-zA-DF-Z]|[-+]?(?:\d*\.\d+|\d+\.?\d*)(?:[eE][-+]?\d+)?/g)||[];
 let result=[],command=null,index=0;
 const counts={M:2,L:2,H:1,V:1,C:6,S:4,Q:4,T:2,A:7,Z:0};
 for(const token of tokens){if(/^[a-z]$/i.test(token)){command=token;index=0;if(!(command.toUpperCase() in counts))throw Error('Unsupported path command '+command);result.push(token);continue}
 if(!command||!counts[command.toUpperCase()])throw Error('Invalid path');
 const position=index%counts[command.toUpperCase()];const arc=command.toUpperCase()==='A';result.push(arc&&[2,3,4].includes(position)?token:String(Number(token)*factor));index++;
 }
 return result.join(' ');
}
function scaleSvg(svg){
 let result=svg.replace(/\b(width|height|x|y|x1|y1|x2|y2|cx|cy|r|rx|ry|stroke-width|stroke-dashoffset|stroke-dasharray|viewBox|points|d)="([^"]*)"/g,(whole,key,value)=>`${key}="${key==='d'?scalePath(value):numericList(value)}"`);
 result=result.replace(/<desc>[\s\S]*?<\/desc>/,'<desc>Troquel de 1_Bandejas_Automontables.dwg ampliado exactamente por un factor de 10 respecto al SVG de Bandejas_separadas. Se han multiplicado geometria, pagina, margenes y grosores de linea por 10. Arcos y circulos conservados como curvas.</desc>');
 return result;
}
const files=fs.readdirSync(source).filter(n=>n.endsWith('.svg')).sort();if(files.length!==59)throw Error('Expected 59 source SVGs');
const hashes=[];let attributes=0,arcs=0,circles=0;
for(const file of files){const original=fs.readFileSync(path.join(source,file),'utf8'),scaled=scaleSvg(original);const before=[...original.matchAll(/\b(width|height|x|y|x1|y1|x2|y2|cx|cy|r|rx|ry|stroke-width|stroke-dashoffset|stroke-dasharray|viewBox|points|d)="([^"]*)"/g)],after=[...scaled.matchAll(/\b(width|height|x|y|x1|y1|x2|y2|cx|cy|r|rx|ry|stroke-width|stroke-dashoffset|stroke-dasharray|viewBox|points|d)="([^"]*)"/g)];
 if(before.length!==after.length)throw Error('Attribute count changed');
 for(let i=0;i<before.length;i++){let b=before[i],a=after[i];if(b[1]!==a[1]||a[2]!== (b[1]==='d'?scalePath(b[2]):numericList(b[2])))throw Error('Scale check failed: '+file);attributes++;}
 arcs+=(scaled.match(/<path\b/g)||[]).length;circles+=(scaled.match(/<circle\b/g)||[]).length;
 fs.writeFileSync(path.join(out,file),scaled);hashes.push({archivo:file,sha256_origen:crypto.createHash('sha256').update(original).digest('hex'),sha256_x10:crypto.createHash('sha256').update(scaled).digest('hex')});
}
let rows=fs.readFileSync(path.join(source,'Inventario.csv'),'utf8').trimEnd().split(/\r?\n/);let headers=rows.shift().split(';');headers[5]='X_original_x10';headers[6]='Y_original_x10';headers[7]='Ancho_x10';headers[8]='Alto_x10';let csv=rows.map(row=>{let c=row.split(';');for(let i=5;i<=8;i++)c[i]=String(Number(c[i])*factor);return c.join(';')});fs.writeFileSync(path.join(out,'Inventario.csv'),headers.join(';')+'\r\n'+csv.join('\r\n')+'\r\n');
const originalInventory=JSON.parse(fs.readFileSync(path.join(source,'_revision/inventario.json')));const inventory=originalInventory.map(g=>({...g,b:g.b.map(n=>n*factor),fullBounds:g.fullBounds.map(n=>n*factor),viewBox:g.viewBox.map(n=>n*factor),factor_escala:factor}));fs.writeFileSync(path.join(out,'_revision/inventario.json'),JSON.stringify(inventory,null,2));
let cards=files.map(file=>{const s=fs.readFileSync(path.join(out,file),'utf8');let root=s.match(/<svg\b([^>]*)>/)[1],inside=s.slice(s.indexOf('>',s.indexOf('<svg'))+1,s.lastIndexOf('</svg>'));return `<article><a href="${file}">${file.slice(0,-4)}</a><svg ${root}>${inside}</svg></article>`}).join('');
fs.writeFileSync(path.join(out,'Catalogo.html'),`<!doctype html><html lang="es"><meta charset="utf-8"><title>Bandejas a escala x10</title><style>body{font:16px system-ui;background:#eceff1;margin:24px}main{display:grid;grid-template-columns:repeat(auto-fill,minmax(320px,1fr));gap:16px}article{background:white;padding:12px;border-radius:8px}article svg{width:100%;height:290px;background:#20262c}article svg [stroke]{vector-effect:non-scaling-stroke;stroke-width:.8}a{color:#245}h1{font-size:26px}</style><h1>59 troqueles de bandejas — escala x10</h1><p>Todos los SVG tienen la geometria, el tamaño de pagina y los grosores multiplicados por 10 respecto a Bandejas_separadas. Las miniaturas se ajustan al espacio disponible.</p><p><a href="_revision/Mapa_original.png">Mapa de identificadores</a> · <a href="LEEME.txt">Notas</a></p><main>${cards}</main></html>`);
fs.copyFileSync(path.join(source,'_revision/Mapa_original.png'),path.join(out,'_revision/Mapa_original.png'));
fs.writeFileSync(path.join(out,'LEEME.txt'),`BANDEJAS A ESCALA X10\n====================\n\n59 SVG ampliados exactamente 10 veces respecto a los archivos de la carpeta\nhermana Bandejas_separadas. Se conservan los mismos nombres y modelos.\n\nSe han multiplicado por 10 las coordenadas, radios, dimensiones de pagina,\nmargenes y grosores de linea. La ampliacion esta aplicada directamente a\nla geometria SVG, sin depender de transformaciones de grupo. Los arcos\ny circulos siguen siendo curvas vectoriales. El grosor pasa de 0,25 a 2,5.\nLas unidades SVG siguen siendo las mismas: no se ha hecho otro cambio de unidades.\n\nCatalogo.html permite localizar y abrir los modelos. Las miniaturas se ajustan\na su tarjeta; la ampliacion real se encuentra en los SVG. Inventario.csv contiene\nlas dimensiones nuevas. El mapa conserva los identificadores y posiciones del\nplano de origen como referencia; no es una plantilla a escala para imprimir.\n\nLos modelos y clasificaciones son los mismos de la separacion anterior:\nC1: 15; C3: 13; C5: 7; C8: 2; sin calibre indicado: 22.\nC5_Bandeja_07 conserva el esquema fragmentado que ya existia en el DWG.\n\n_revision/Validacion_escala.json registra la comprobacion de escala y las\nhuellas de los archivos originales y ampliados. La carpeta Bandejas_separadas,\nel DWG y los estuches de la primera tarea no se han modificado.\n`);
const report={factor_escala:factor,carpeta_origen:source,carpeta_destino:out,archivos_svg:files.length,atributos_comprobados:attributes,arcos:arcs,circulos:circles,geometria:'Coordenadas y radios multiplicados directamente por 10; rotaciones y banderas de arco conservadas.',grosores:'Multiplicados por 10',pagina:'Dimensiones y viewBox multiplicados por 10',archivos:hashes};fs.writeFileSync(path.join(out,'_revision/Validacion_escala.json'),JSON.stringify(report,null,2));console.log(JSON.stringify({...report,archivos:undefined},null,2));
