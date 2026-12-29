//! One-hit resource snapshot. The chaos example and the enemy hit are independent.

pub(super) struct HitPools {
    pub life: f64,
    pub ward: f64,
    pub guard: f64,
    pub nightguard: f64,
    /// Available ES damage capacity before bypass, normal and chaos respectively.
    pub es: [f64; 2],
    pub es_bypass: f64,
    pub eternal_life: bool,
    pub mana: f64,
    pub mana_fraction: f64,
    /// Independent damage-before-you redirect pools: `[companion, shade]`.
    pub redirects: [(f64, f64); 2],
}

impl HitPools {
    pub fn redirect_slot(&self, index: usize, hit: f64) -> f64 {
        let (frac, cap) = self.redirects[index];
        (hit * frac).min(cap)
    }

    pub fn redirect(&self, hit: f64) -> f64 {
        (self.redirect_slot(0, hit) + self.redirect_slot(1, hit)).min(hit)
    }

    fn after_guard(&self, hit: f64) -> f64 {
        (hit - self.redirect(hit) - self.guard).max(0.)
    }

    pub fn reserve(&self, hit: f64) -> f64 {
        self.after_guard(hit).min(self.nightguard)
    }

    fn gross_before_redirect(&self, own: f64) -> f64 {
        // Solve H - min(H*f0, c0) - min(H*f1, c1) = own via saturation breakpoints.
        let mut pairs = self.redirects;
        let sat = |(f, c): (f64, f64)| if f > 0. { c / f } else { f64::INFINITY };
        if sat(pairs[1]) < sat(pairs[0]) {
            pairs.swap(0, 1);
        }
        let [(f0, c0), (f1, c1)] = pairs;
        let rem_both = 1. - f0 - f1;
        if rem_both > 0. {
            let h = own / rem_both;
            if h <= sat((f0, c0)) {
                return h;
            }
        }
        let rem_second = 1. - f1;
        if rem_second > 0. {
            let h = (own + c0) / rem_second;
            if h <= sat((f1, c1)) {
                return h;
            }
        }
        own + c0 + c1
    }

    pub fn capacity(&self, immediate: f64) -> [f64; 2] {
        // Ward protects only against lethal damage. Delayed loss applies to life alone.
        let protected = (self.life + self.ward) / immediate;
        let f = self.mana_fraction;
        let mana = if f >= 1. {
            self.mana
        } else {
            (protected * f / (1. - f)).min(self.mana)
        };
        let l_mom = protected + mana;
        let b = self.es_bypass;
        self.es.map(|es| {
            let own_core = if self.eternal_life {
                if b >= 1. {
                    l_mom
                } else {
                    l_mom + es / (1. - b)
                }
            } else if b >= 1. {
                l_mom
            } else if b > 0. {
                (l_mom + es).min(l_mom / b)
            } else {
                l_mom + es
            };
            let own = (own_core + self.guard + self.nightguard).max(0.);
            self.gross_before_redirect(own)
        })
    }

    /// Returns damage absorbed by ES, immediate life loss and deferred life loss.
    pub fn chaos_hit(&self, hit: f64, delayed: f64) -> (f64, f64, f64) {
        let damage = (self.after_guard(hit) - self.nightguard).max(0.);
        let b = self.es_bypass;
        let (absorbed, after_es) = if self.eternal_life {
            if b >= 1. {
                (0., damage)
            } else {
                let covered = damage.min(self.es[1] / (1. - b));
                (covered * (1. - b), damage - covered)
            }
        } else {
            let absorbed = (damage * (1. - b)).min(self.es[1]);
            (absorbed, damage - absorbed)
        };
        let mana_taken = (after_es * self.mana_fraction).min(self.mana);
        let life = (after_es - mana_taken).max(0.);
        let loss = life * (1. - delayed);
        let protected = if loss >= self.life {
            (loss - (self.life - 1.).max(0.)).min(self.ward)
        } else {
            0.
        };
        (absorbed, loss - protected, life * delayed)
    }
}
