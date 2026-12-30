// Puts the app for phones together: node build.js <website>/public/transfer
const fs=require('fs'),path=require('path'),to=process.argv[2],from=f=>path.join(__dirname,f);
const page=fs.readFileSync(from('page.html'),'utf8'),parts=page.split('{{way}}');if(parts.length!==2)throw Error('The page has no place for way.js');
fs.mkdirSync(to,{recursive:true});
// In one file, so that a phone never keeps an old half beside a new one.
fs.writeFileSync(path.join(to,'index.html'),parts.join(fs.readFileSync(from('way.js'),'utf8').trimEnd()));
for(const f of ['helper.js','scan.js','app.webmanifest','icon-192.png','icon-512.png','icon-round.png'])fs.copyFileSync(from(f),path.join(to,f));
// Who made what, with the licences.
fs.copyFileSync(from('../../../CREDITS.md'),path.join(to,'credits.txt'));
