// What each part of a rocket is, what it does and where it goes: shown when
// the pointer rests on a part in the tree.

export interface PartGuide {
  what: string;
  does: string;
  where: string;
}

const BY_KIND: Record<string, PartGuide> = {
  nosecone: {
    what: "The pointed front of the rocket.",
    does: "Parts the air with little drag and carries the nose's share of heating, which is highest at the tip. It often pops off at apogee to let the parachute out.",
    where: "At the very front. Its shoulder slides into the top of the first body tube.",
  },
  bodytube: {
    what: "A section of the rocket's outer tube.",
    does: "Carries the flight loads (thrust, drag and bending) and holds the motor, parachutes and electronics inside.",
    where: "Makes up the airframe between the nose and the tail. Couplers join one tube to the next.",
  },
  transition: {
    what: "A cone that joins two tubes of different diameters.",
    does: "Smooths the airflow between the two diameters. A shoulder joins it to each tube.",
    where: "Between a wider and a narrower body tube, or as a tail cone at the back.",
  },
  tubecoupler: {
    what: "A short tube that fits snugly inside two body tubes.",
    does: "Joins two tube sections and stiffens the joint against bending. On a separation joint it is glued to one tube and slides into the other.",
    where: "Inside the airframe, half in each of the two tubes it joins.",
  },
  innertube: {
    what: "A tube inside the airframe, usually the motor mount tube.",
    does: "Holds the motor in line with the rocket's axis and passes its thrust to the centering rings.",
    where: "Along the axis at the back, held by centering rings, with its rear end at the tail.",
  },
  centeringring: {
    what: "A flat ring between the motor tube and the body tube.",
    does: "Centres the motor tube and carries the motor's thrust out into the body tube through its glue joints.",
    where: "Around the motor tube, usually one at each end of it and sometimes one in the middle.",
  },
  bulkhead: {
    what: "A solid disc across the inside of a tube.",
    does: "Seals off a section, for example to keep ejection gas out of an electronics bay, and anchors the shock cord through an eye bolt.",
    where: "Inside a tube, coupler or nose shoulder, usually where a recovery harness is tied on.",
  },
  engineblock: {
    what: "A thrust ring inside the motor tube.",
    does: "Stops the motor sliding forward and passes its thrust into the motor tube.",
    where: "Inside the front end of the motor tube, just ahead of the motor.",
  },
  trapezoidfinset: {
    what: "The fins: flat blades round the tail.",
    does: "Move the centre of pressure behind the centre of gravity, so the rocket flies point first. They see high bending loads and can flutter if too thin.",
    where: "Round the back of the lowest body tube, glued to it or through the wall to the motor tube.",
  },
  tubefinset: {
    what: "Short tubes used as fins.",
    does: "Stabilise the rocket like flat fins, with a stiff, compact shape.",
    where: "Round the back of the lowest body tube.",
  },
  launchlug: {
    what: "A small tube on the side of the rocket.",
    does: "Slides over the launch rod, keeping the rocket pointed until it is fast enough for its fins to steer it.",
    where: "On the outside of the body tube, near the centre of gravity.",
  },
  railbutton: {
    what: "A small button that slides in a launch rail's slot.",
    does: "Guides the rocket up the rail until it has flying speed. It takes the side load from wind on the rail.",
    where: "Screwed to the outside of the body tube, usually one near the tail and one near the centre of gravity.",
  },
  parachute: {
    what: "The parachute.",
    does: "Slows the rocket for a safe landing. Its opening jerk is one of the largest loads on the shock cord and the anchors.",
    where: "Packed inside a body tube, tied to the shock cord, and pushed out at apogee or at a set altitude.",
  },
  streamer: {
    what: "A recovery streamer.",
    does: "Slows a small rocket by drag, with less drift than a parachute.",
    where: "Packed in the body tube and tied to the shock cord.",
  },
  shockcord: {
    what: "The shock cord: a strong cord or strap.",
    does: "Ties the separated parts together and absorbs the jerk when the parachute opens.",
    where: "Inside the body tube, between the anchors (eye bolts or mounts) of the parts that separate.",
  },
  masscomponent: {
    what: "A part stored only by its mass.",
    does: "Counts towards the rocket's weight and balance.",
    where: "Inside the airframe, at the position set in the design.",
  },
  stage: {
    what: "A stage of the rocket.",
    does: "Groups the parts that fly together. Lower stages drop away when they burn out.",
    where: "Stages stack from the nose down.",
  },
  podset: {
    what: "Pods outside the main body.",
    does: "Carry extra tubes or motors beside the main airframe.",
    where: "Round the outside of the body tube.",
  },
  parallelstage: {
    what: "Strap-on boosters.",
    does: "Add thrust at lift-off and drop away when they burn out.",
    where: "Beside the core stage.",
  },
};
BY_KIND.ellipticalfinset = BY_KIND.trapezoidfinset;
BY_KIND.freeformfinset = BY_KIND.trapezoidfinset;

/** Parts recognised by name: hardware that designs store as plain mass. */
const BY_NAME: [RegExp, PartGuide][] = [
  [/eye ?bolt|u-?bolt|eye ?nut/i, {
    what: "An eye bolt: a bolt with a loop at one end, held by a nut.",
    does: "Anchors the shock cord. It takes the full parachute opening load, so it must be rated for it (forged, not bent wire).",
    where: "Through a bulkhead or the nose cone's base, with the loop facing the parachute bay.",
  }],
  [/quick ?link|maillon|carabiner|shackle/i, {
    what: "A quick link: a screw-shut metal link.",
    does: "Joins the shock cord to an eye bolt or parachute so you can unclip it between flights. It carries the full opening load.",
    where: "At each end of the shock cord, clipped to the anchors and the parachute's swivel or loop.",
  }],
  [/swivel/i, {
    what: "A swivel.",
    does: "Stops the parachute's lines twisting as it spins.",
    where: "Between the shock cord and the parachute's lines.",
  }],
  [/retainer|motor ?clip|motor ?hook/i, {
    what: "A motor retainer.",
    does: "Holds the motor in so ejection gas can't push it out backwards. Thrust goes forward through the motor's thrust ring, not through the retainer.",
    where: "On the back end of the motor tube, screwed or glued on.",
  }],
  [/nomex|blanket|protector|chute ?wadding|wadding|deployment ?bag|d-?bag/i, {
    what: "A parachute protector (Nomex blanket or deployment bag).",
    does: "Shields the parachute from the hot ejection gas so it doesn't melt or burn.",
    where: "Wrapped round the folded parachute, between it and the ejection charge, tied to the shock cord.",
  }],
  [/kevlar|aramid|tubular nylon|shock ?cord|harness|tether/i, {
    what: "A shock cord (recovery harness).",
    does: "Ties the separated parts together and absorbs the jerk when the parachute opens. Kevlar near the motor resists ejection heat.",
    where: "Inside the body tube, between the anchors of the parts that separate.",
  }],
  [/altimeter|flight ?computer|avionics|tracker|gps|telemetry|stratologger|easymini|eggtimer|raven/i, {
    what: "Flight electronics: an altimeter, flight computer or tracker.",
    does: "Records the flight and can fire the ejection charges at apogee and at a set altitude. A tracker helps you find the rocket.",
    where: "In an electronics bay, usually inside a coupler between two bulkheads, with vent holes to the outside air.",
  }],
  [/battery|lipo|9 ?v/i, {
    what: "A battery.",
    does: "Powers the flight electronics.",
    where: "In the electronics bay, held down firmly so it can't move under thrust.",
  }],
  [/sled|e-?bay|av-?bay|electronics ?bay/i, {
    what: "An electronics bay or sled.",
    does: "Carries the altimeter, battery and switches, sealed from ejection gas.",
    where: "Inside a coupler between two bulkheads.",
  }],
  [/charge|ejection|black ?powder|bp\b|cap\b|well/i, {
    what: "An ejection charge or charge well.",
    does: "A small black-powder charge that pressurises a bay to push out the nose cone or the next section.",
    where: "On a bulkhead facing the bay it separates.",
  }],
  [/nose ?weight|ballast|clay|weight/i, {
    what: "Ballast (nose weight).",
    does: "Moves the centre of gravity forward to make the rocket more stable.",
    where: "As far forward as possible, usually in the nose cone.",
  }],
  [/shear ?pin|rivet|screw|bolt|nut|washer/i, {
    what: "Fasteners (shear pins, rivets, screws or nuts).",
    does: "Hold parts together. Shear pins keep a joint closed in flight and break cleanly when the ejection charge fires.",
    where: "Through the airframe at a joint, or on the part they hold.",
  }],
  [/payload/i, {
    what: "A payload.",
    does: "Whatever the rocket carries: an experiment, a camera or a mass simulator.",
    where: "In a payload bay, usually just behind the nose cone.",
  }],
  [/camera/i, {
    what: "A camera.",
    does: "Films the flight.",
    where: "In a bay with a window, or in a shroud on the outside.",
  }],
  [/motor|engine|casing|reload/i, {
    what: "Motor hardware or motor mass.",
    does: "The motor makes the thrust. A reusable casing holds a reload.",
    where: "In the motor tube at the back.",
  }],
];

export function guideFor(kind: string, name: string): PartGuide | null {
  // Named hardware first: a mass component or shock cord called "Kevlar
  // shock cord" or "Nose eye bolt" is better described by its name.
  if (kind === "masscomponent" || kind === "shockcord" || kind === "bulkhead") {
    for (const [re, g] of BY_NAME) if (re.test(name)) return g;
  }
  return BY_KIND[kind] ?? null;
}
