export const EASE = [0.22, 1, 0.36, 1] as const;
export const GLIDE = { type: "spring", stiffness: 520, damping: 40 } as const;
export const SOFT = { type: "spring", stiffness: 300, damping: 26 } as const;
export const FILL = { type: "spring", stiffness: 170, damping: 26, mass: 0.9 } as const;
export const CLOSE = { duration: 0.45, ease: [0.65, 0, 0.35, 1] } as const;
export const OPEN = { type: "spring", duration: 0.7, bounce: 0.16 } as const;
