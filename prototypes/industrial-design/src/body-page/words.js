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
    ['Waveform', 'A tab on the glass.'],
    ['Exit and the automatic loop', 'One push on the orange loop knob does both.'],
    ['Beat 1', 'Hold the big knob, as in the screen prototype. This model doesn’t do it yet.'],
    ['Echo, Reverb, Beats, Amount', 'Echo and Reverb are one switch. Each channel has its own Effect knob, in place of a key and the two shared knobs.'],
    ['Headphones: master', 'The right end of the headphones mix knob.'],
    ['Trim, two knobs', 'Gone. Trim makes a quiet track as loud as the others. The Mac app can measure how loud each track is before you play it. This is a proposal, not decided.'],
  ],
}

export const DECIDES = {
  title: 'The wheel decides the box',
  text: (n) => `With a ${n.now.inch} inch screen, a small wheel makes the box less deep, but not narrower. The screen and the knob beside it already need ${n[124].w} mm, so 124 and 190 are equally wide. Only the 238 makes the box wider.`,
  under: {
    124: (n) => `You win ${n[190].d - n[124].d} mm of depth. But the wheel is shorter than a hand, and the loop keys have to move next to Cue and Play.`,
    190: (n) => `A whole hand fits on the wheel. The box is still ${n.club.d - n[190].d} mm less deep than a big club player.`,
    238: (n) => `The most room to turn and scratch. The box gets ${n[238].w - n[190].w} mm wider and ${n[238].d - n[190].d} mm deeper than with the 190.`,
  },
  club: (n) => `A big club player, for comparison. Its wheel is ${n.club.wheel} mm. Where the wheel sits in this outline is my guess.`,
  hand: (n) => `A hand of ${n.hand} mm and a bank card.`,
  same: 'Everything is drawn from above, at the same scale.',
  advice: (n) => `My advice: 190. It is ${n.club.wheel - 190} mm smaller than the wheel in clubs, your whole hand fits on it, and it costs no extra width.`,
}

export const BUILT = {
  title: 'How it is built',
  text: (n) => [
    `Plate was one thick sheet, ${n.was.thick} mm, with a bend. Now each box has two flat sheets of ${n.now.thick} mm. A laser cuts them, and screws hold them on a black body, also made from flat parts.`,
    'The front sheet lies almost flat under your hands. The back sheet leans towards your eyes and holds the screen. They meet in one straight dark line that runs through all three boxes.',
    'To move a key, you cut one new flat sheet. Everything else stays.',
  ],
  side: 'One player from the side, cut open. Grey is the wheel, black is the screen, green is the computer.',
  open: 'Open the box in 3D',
  cost: 'What the metal and the body could cost',
  sum: (first, now) => `The first Plate: ${first}. Now: ${now}. It is cheaper because nothing is milled and nothing is bent. The two ranges overlap, so a real offer can still surprise us.`,
}

export const ADVICE = {
  title: 'My advice',
  text: [
    'Start with the 190 mm wheel, and build this flat version first: in cardboard, then as one real sheet. A new layout is only a new flat sheet, so a mistake is cheap.',
    'Choose the wheel with your own hand. Cut three discs from cardboard, 124, 190 and 238 mm, and lay your hand on them for a few minutes.',
  ],
}

export const ASK = {
  title: 'Three questions for you',
  list: [
    ['Is this the direction?', 'This is Plate, built the simple way of Kit. You can still say Kit or Disc. My advice: go on with this one.'],
    ['Which wheel: 124, 190 or 238 mm?', 'My advice: 190. Try the cardboard discs before you decide.'],
    ['Did I take something away that you use?', 'Above all, think of Trim on the mixer. My advice: leave it out, and let the Mac app make all tracks equally loud.'],
  ],
}

export const SURE = {
  title: 'How sure is this?',
  text: [
    'Measured: a program checked every gap between two controls, the way of every slider and the room under the metal, for all three wheels. The size of the screen comes from the drawing of its maker. The sizes of hands and other parts come from published sources, or they are my estimates, and the project folder says which.',
    'Not tried: no real hand has touched this. No real part has been inside it. Nobody has looked at it in a dark booth. A cardboard model at real size is the first honest test.',
  ],
  screen: ['The picture on the glass is only an example. The screen is designed separately: ', 'see the screen prototype', '../dj-deck-screen/strip-3/'],
  first: ['The three designs of the first round are still there: ', 'Plate, Kit and Disc', '../dj-industrial-design/'],
}
