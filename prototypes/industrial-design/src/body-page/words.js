// The words on the page of the second round. Numbers about the models come in as `n`, read from the models by scripts/build-body.js.
export const TITLE = 'Your decks, second round'
export const ABOUT = 'One design for two players and a mixer, with three sizes of wheel.'

/** Shown in the corner of the model. */
export const HINTS = {
  mouse: 'Drag to turn it. Point at a control to see what it does, then try it.',
  finger: 'Drag the boxes to turn them. Press the keys, move the sliders, spin the wheel.',
  open: ['Open box', 'Point at a part to see what it is.'],
  openFinger: ['Open box', 'Tap a part to see what it is.'],
  beside: (n) => ['For scale', `A hand of ${n.hand} mm, a middle size, and a bank card.`],
  handOn: (n) => ['Hand on the wheel', `A hand of ${n.hand} mm, a middle size. Now change the wheel.`],
}

export const TRY = [
  'Push the orange knob to start or leave a loop. Turn it to make the loop half as long, or twice as long.',
  'Press Play. Then hold the wheel and turn it with your hand.',
  'Touch Browse on the glass. Turn the big knob beside it to move through the list, and push it to load a track.',
  'Tap the small switch on the mixer: Echo or Reverb.',
  'Open the box, and see where the computer goes.',
]

export const CHANGED = {
  title: 'What changed',
  text: 'I started again from Plate, the first of the three designs. I took controls away, and gave the others more room.',
  rows: (n) => [
    ['Controls on one player', n.was.player, n.now.player],
    ['Controls on the mixer', n.was.mixer, n.now.mixer],
    ['Tabs and switches on the glass, beside the waveform', 'none drawn', n.glass],
    ['Smallest gap between two keys', `${n.was.keys} mm`, `${n.now.keys} mm`],
    ['Smallest gap between two knobs', `${n.was.knobs} mm`, `${n.now.knobs} mm`],
    ['Smallest gap between Loop in, Loop out, Cue and Play', `${n.was.most} mm`, `${n.now.most} mm`],
    ['Screen', `${n.was.inch} inch`, `${n.now.inch} inch`],
    ['One player', `${n.was.size} mm`, `${n.now.size} mm`],
  ],
  note: 'Now means the 190 mm wheel. The gaps are measured from edge to edge. Screens and sockets don’t count as controls.',
  where: 'Where the missing ones went',
  gone: [
    ['Slip, Quantize, Key lock', 'On the glass, left of the waveform.'],
    ['Waveform', 'A tab on the glass. So there is no key on the box any more that takes you back to the waveform.'],
    ['Exit and the automatic loop', 'One push on the orange loop knob does both.'],
    ['Beat 1', 'My proposal: hold the big knob for a moment. This model doesn’t do it yet.'],
    ['Echo, Reverb, Beats, Amount', 'Echo and Reverb are one switch. Each channel has its own Effect knob, in place of a key. Beats, the time between two echoes, is gone: it would follow the tempo.'],
    ['Headphones: master', 'The right end of the headphones mix knob.'],
    ['Trim, two knobs', 'Gone. Trim makes a quiet track as loud as the others. The Mac app can measure how loud each track is before you play it. This is a proposal, not decided.'],
  ],
}

export const DECIDES = {
  title: 'The wheel decides the box',
  text: (n) => `With a ${n.now.inch} inch screen, a small wheel makes the box less deep, but hardly narrower. The screen and the knob beside it already need ${n[124].need} mm, and the 190 wheel needs ${n[190].need}. I made both boxes ${n[190].w} mm wide. Only the 238 makes the box wider.`,
  under: {
    124: (n) => `You win ${n[190].d - n[124].d} mm of depth. But the wheel is shorter than a hand. The loop keys stand beside Cue and Play here, so your hand doesn’t hang over Cue when you press them.`,
    190: (n) => `A middle-size hand just covers the wheel. The disc in the middle, where you scratch, is ${n[190].disc} mm. The box is still ${n.club.d - n[190].d} mm less deep than a big club player.`,
    238: (n) => `The most room to turn and scratch, on a disc of ${n[238].disc} mm. The box gets ${n[238].w - n[190].w} mm wider and ${n[238].d - n[190].d} mm deeper than with the 190.`,
  },
  club: (n) => `A big club player, for comparison. Its wheel is ${n.club.wheel} mm. Where the wheel sits in this outline is my guess.`,
  hand: (n) => `A hand of ${n.hand} mm and a bank card.`,
  same: 'Everything is drawn from above, at the same scale.',
  advice: (n) => `My advice: 190. It is ${n.club.wheel - 190} mm smaller than the wheel in clubs, a middle-size hand covers it, and it costs almost no extra width. I don’t know your hand, so try it first.`,
}

export const BUILT = {
  title: 'How it is built',
  text: (n) => [
    `Plate was one thick sheet, ${n.was.thick} mm, with a bend. Now each box has two flat sheets of ${n.now.thick} mm. A laser cuts them, and screws hold them on a black body, also made from flat parts.`,
    'The front sheet lies almost flat under your hands. The back sheet leans towards your eyes and holds the screen. They meet in one straight dark line that runs through all three boxes.',
    'To move a key, you order one new flat sheet, and you move the switch under it. The box stays.',
    'Black blocks in the corners take the screws, and small brackets hold the screen. A flat cable goes from the computer to the sound card.',
  ],
  side: 'One player from the side, cut open. Grey is the wheel, black is the screen, green is the computer.',
  open: 'Open the box in 3D',
  cost: 'What the metal and the body could cost',
  sum: (c, e) => [
    `Without tax, the first Plate would cost ${e(c.total.first)} and the new one ${e(c.total.second)}. So the new one is not clearly cheaper to make once. It has no bend that can go wrong, and that is the real gain.`,
    `A new layout for one player later: ${e(c.later.second)} now, ${e(c.later.first)} for the first Plate.`,
    `One shop could make the six grey sheets, finished and with the words on them. Then the new case costs ${e(c.oneShop.second)}.`,
    `The two turned wheels are not in these prices. They could cost ${e(c.wheels)}, as much as the whole case.`,
  ],
}

export const ADVICE = {
  title: 'My advice',
  text: (e, c) => [
    `Start with the 190 mm wheel, and build one player in cardboard first. It costs almost nothing. A mistake in metal costs a new sheet, ${e(c.later.second)}.`,
    'Choose the wheel with your own hand. Cut three discs from cardboard, 124, 190 and 238 mm, and lay your hand on them for a few minutes.',
    'Then press Loop in on the cardboard without touching Cue. The loop keys lie behind Cue and Play, as on the first Plate, so your hand passes over them. If that goes wrong, the keys can stand side by side, as in the 124 box. The box then gets about 45 mm wider.',
  ],
}

export const ASK = {
  title: 'Three questions for you',
  list: [
    ['Is this the direction?', 'This is Plate, built the simple way of Kit. You can still say Kit or Disc. My advice: go on with this one.'],
    ['Which wheel: 124, 190 or 238 mm?', 'My advice: 190. Try the cardboard discs before you decide.'],
    ['Did I take something away that you use?', 'Think of three things: Trim on the mixer, the time between two echoes, and a key that goes back to the waveform. My advice: leave all three out, and let the Mac app make all tracks equally loud. If you miss the waveform key in the cardboard model, there is room for one.'],
  ],
}

export const SURE = {
  title: 'How sure is this?',
  text: [
    'Measured: a program checked the gaps between the controls on each sheet, the way of every slider, and that the parts in the box don’t touch, for all three wheels. The size of the screen comes from the drawing of its maker. The sizes of hands and other parts come from published sources, or they are my estimates, and the project folder says which.',
    'Not tried: no real hand has touched this, and no real part has been inside it. A cardboard model at real size is the first honest test. Nobody has tested if the sound card works well on a flat cable of 18 to 25 cm.',
    'A weak point: in a dark room you can hardly read the dark words on the grey metal. Press Dark room to see it. The lights and the screen stay clear. The dark colour has light words, and they read better.',
    'The players move as they should, but there is no sound. The mixer is only a drawing: its knobs turn, and the level lights don’t follow.',
  ],
  screen: ['The picture on the glass is only an example. The screen is designed separately: ', 'see the screen prototype', '../dj-deck-screen/strip-3/'],
  first: ['The three designs of the first round are still there: ', 'Plate, Kit and Disc', '../dj-industrial-design/'],
}
