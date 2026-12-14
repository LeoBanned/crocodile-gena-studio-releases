import { mountains, crystal, rim } from './winter-art';

// The client and store run in separate documents. Scope both to the plugin surface.
export function winterStyle(surface: string): string {
  return `
    .cgs-manifest-winter > section {
      position:relative;
      isolation:isolate;
      min-width:0;
      box-shadow:inset 0 1px 3px #d8f6ff66,inset 0 0 22px #78caff18,0 6px 16px #04132755 !important;
    }
    .cgs-manifest-winter > section::before,
    #crocodile-manifest-panel[data-mode="full"]::before {
      content:"";
      pointer-events:none;
      position:absolute;
      z-index:2;
      inset:0;
      width:auto;
      height:auto;
      opacity:.85;
      background:none;
      border-radius:inherit;
      border-image:url("${rim}") 180 400 180 / min(26px,21%) min(58px,19%) stretch;
      mix-blend-mode:screen;
    }
    .cgs-manifest-winter > section::before {
      border-image-width:18px 39px;
      opacity:.74;
    }
    :is(${surface}) {
      position: relative;
      isolation: isolate;
      overflow: hidden;
      background: linear-gradient(100deg,#0b121ff7 5%,#0b1528d9 48%,#07132655),
        url("${mountains}") center right / cover no-repeat, #0d1828 !important;
      border: 1px solid #86cfff68 !important;
      box-shadow: inset 0 1px 2px #dcf9ff55, inset 0 -3px 14px #72ceff1a, 0 12px 28px #02091333 !important;
    }
    :is(${surface})::after {
      content: "";
      position: absolute;
      pointer-events: none;
      z-index: -1;
      inset: -100px 0 0;
      opacity: .6;
      background: url("${crystal}") 94% 52% / 19px 19px no-repeat,
        url("${crystal}") 72% 77% / 11px 11px no-repeat,
        radial-gradient(circle,#defaff 1px, transparent 1.5px) 0 0/86px 100px,
        radial-gradient(circle,#defaff 0.6px, transparent 1px) 25px 20px/53px 50px;
      mask-image: linear-gradient(to right,transparent 5%,#000 85%);
    }
    @media (prefers-reduced-motion:no-preference) {
      :is(${surface})::after { animation:cgs-manifest-snow 14s linear infinite }
      @keyframes cgs-manifest-snow {
        to { background-position:94% 52%,72% 77%,0 100px,25px 120px }
      }
    }
    .cgs-manifest-winter button:hover:not(:disabled) { filter:brightness(1.25) }
    .cgs-manifest-winter button:focus-visible, #crocodile-manifest-panel button:focus-visible,
    #crocodile-manifest-modal button:focus-visible { outline:2px solid #adf1ff; outline-offset:-3px }
  `;
}
