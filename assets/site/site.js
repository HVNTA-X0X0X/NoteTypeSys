const find=document.getElementById("find"),list=document.getElementById("pages"),all=[...list.childNodes];
find.addEventListener("input",()=>{
  const words=find.value.toLowerCase().split(/\s+/).filter(Boolean);
  if(!words.length){list.replaceChildren(...all);return}
  const hits=PAGES.map(p=>{
    const title=p[1].toLowerCase(),text=p[2].toLowerCase();
    if(!words.every(w=>title.includes(w)||text.includes(w)))return null;
    return[words.filter(w=>title.includes(w)).length,p];
  }).filter(Boolean).sort((a,b)=>b[0]-a[0]).slice(0,40);
  list.replaceChildren(...hits.map(([,p])=>{const a=document.createElement("a");a.href=p[0];a.textContent=p[1];return a}));
});
