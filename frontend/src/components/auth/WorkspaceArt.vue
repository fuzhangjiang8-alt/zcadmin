<template>
  <!-- 装饰性分层工作空间插图；不加载外部资源，也不参与表单焦点顺序。 -->
  <svg aria-hidden="true" viewBox="0 0 540 380" fill="none">
    <defs>
      <linearGradient id="glass" x1="0" y1="0" x2="1" y2="1">
        <stop stop-color="#e1fcff" /><stop offset=".42" stop-color="#88afff" />
        <stop offset="1" stop-color="#5241f5" />
      </linearGradient>
      <linearGradient id="edge">
        <stop stop-color="#6177ff" /><stop offset=".49" stop-color="#4034dc" />
        <stop offset=".51" stop-color="#91baff" /><stop offset="1" stop-color="#4642df" />
      </linearGradient>
      <radialGradient id="bloom"><stop stop-color="#607bff" stop-opacity=".7" /><stop offset="1" stop-color="#5262ff" stop-opacity="0" /></radialGradient>
      <path id="plane" d="M135 139Q115 129 135 118L250 58Q270 48 290 58L405 118Q425 129 405 139L290 199Q270 209 250 199Z" />
      <g id="tile" stroke="#c5ebff" stroke-width="1.2">
        <path d="M125 129v14q0 6 10 11l115 60q20 10 40 0l115-60q10-5 10-11v-14" fill="url(#edge)" />
        <use href="#plane" fill="url(#glass)" />
      </g>
      <g id="node"><circle r="11" fill="#8bdfff" opacity=".15" /><circle r="4" fill="#9bf5ff" stroke="white" /></g>
    </defs>
    <ellipse cx="270" cy="196" rx="268" ry="180" fill="url(#bloom)" />
    <g stroke="#7992ed" opacity=".32">
      <path v-for="n in 9" :key="n" :d="`M${n*60-295} 72l510 266M${n*60-245} 338l510-266`" />
    </g>
    <path d="M24 265l122-64h248l122 64M51 112l98 51h242l98-51M270 252v90" stroke="#99dfff" stroke-dasharray="5 5" />
    <use href="#node" x="24" y="265" /><use href="#node" x="516" y="265" />
    <use href="#node" x="51" y="112" /><use href="#node" x="489" y="112" /><use href="#node" x="270" y="342" />
    <use href="#tile" y="94" opacity=".5" /><use href="#tile" y="47" opacity=".8" /><use href="#tile" />
    <path transform="matrix(3.6 1.87 -3.6 1.87 270 54)" d="M8 10h24L17 25h13l-4 5H8l15-15H8z" fill="white" />
    <path d="M153 99V49m225 38V28m67 174v-42" stroke="#a0e3ff" opacity=".7" />
    <use href="#node" x="153" y="49" /><use href="#node" x="378" y="28" /><use href="#node" x="445" y="160" />
  </svg>
</template>
