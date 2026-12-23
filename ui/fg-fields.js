// Both the desktop module and the Explorer menu use the same INI values.
window.cgsFgFields = (unity = false) => [
  ["fgInput","FG Input","opti-fg-input",{
    upscaler:"Upscaler", ...(!unity && { dlssg:"DLSS-G", nvngxfg:"NvngxFG" })
  }],
  ["fgOutput","FG Output","opti-fg-output",{
    dlssg:"DLSS-G", ...(!unity && { flipmeter:"Flip Meter" })
  }],
  ["fgNvgx","FG Nvngx","opti-fg-nvgx",{ MFGUnlocker:"MFGUnlocker" }]
];

window.cgsSceneUpdate = (installed, latest) => {
  const parse = tag => /^(?:Scene Feed )?v(\d+)\.(\d+)\.(\d+)$/.exec(tag || "")?.slice(1).map(Number);
  const a=parse(installed), b=parse(latest);
  if (!a || !b) return false;
  const i=a.findIndex((part,i)=>part!==b[i]);
  return i>=0 && b[i]>a[i];
};
