//! Fleet-wide circuit breaker.
//!
//! Previne retry storm quando muitos bots falham em sequencia. Cada bot chama
//! `wait_if_open().await` antes de tentar conectar e `record_failure()` /
//! `record_success()` ao final. Se `failure_threshold` falhas ocorrem em
//! `window` recente, o breaker abre por `open_duration` e todos os bots
//! dormem juntos ate la — evitando que 300 bots martelem o login server
//! simultaneamente quando ele ja esta cambaleando.

use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::time::sleep;

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub struct CircuitBreaker {
    /// Unix ms ate quando o breaker permanece aberto (0 = fechado).
    open_until_ms: AtomicI64,
    /// Falhas acumuladas na janela atual.
    window_failures: AtomicU64,
    /// Unix ms do inicio da janela atual.
    window_start_ms: AtomicI64,
    /// Numero de vezes que o breaker abriu (observabilidade).
    pub trips: AtomicU64,

    failure_threshold: u64,
    window: Duration,
    open_duration: Duration,
}

impl CircuitBreaker {
    /// Cria um breaker desligado. `failure_threshold == 0` = breaker inativo
    /// (record/check viram no-op), util pra testes com 1-5 bots onde o storm
    /// nao se manifesta.
    pub fn new(failure_threshold: u64, window: Duration, open_duration: Duration) -> Self {
        Self {
            open_until_ms: AtomicI64::new(0),
            window_failures: AtomicU64::new(0),
            window_start_ms: AtomicI64::new(0),
            trips: AtomicU64::new(0),
            failure_threshold,
            window,
            open_duration,
        }
    }

    /// Regra de ouro para frotas >= 100 bots: trip se 20% da frota falhar em 5s,
    /// abrir por 15s. Deixa o server respirar sem travar o teste indefinidamente.
    pub fn for_fleet_size(bot_count: usize) -> Self {
        if bot_count < 50 {
            // Frota pequena — breaker inativo (backoff per-bot ja cobre)
            return Self::new(0, Duration::from_secs(5), Duration::from_secs(15));
        }
        let threshold = (bot_count / 5).max(20) as u64;
        Self::new(threshold, Duration::from_secs(5), Duration::from_secs(15))
    }

    fn is_active(&self) -> bool {
        self.failure_threshold > 0
    }

    /// Se o breaker estiver aberto, dorme ate fechar. Caso contrario retorna imediato.
    pub async fn wait_if_open(&self) {
        if !self.is_active() {
            return;
        }
        let now = now_ms();
        let open_until = self.open_until_ms.load(Ordering::Relaxed);
        if open_until > now {
            let wait_ms = (open_until - now) as u64;
            sleep(Duration::from_millis(wait_ms)).await;
        }
    }

    /// Registra uma falha. Pode abrir o breaker se o threshold foi atingido.
    pub fn record_failure(&self) {
        if !self.is_active() {
            return;
        }
        let now = now_ms();
        let window_ms = self.window.as_millis() as i64;
        let start = self.window_start_ms.load(Ordering::Relaxed);

        if now - start > window_ms {
            // Janela velha: reseta com 1 falha
            self.window_start_ms.store(now, Ordering::Relaxed);
            self.window_failures.store(1, Ordering::Relaxed);
            return;
        }

        let fails = self.window_failures.fetch_add(1, Ordering::Relaxed) + 1;
        if fails >= self.failure_threshold {
            let open_until = now + self.open_duration.as_millis() as i64;
            // Usa max pra nao encurtar uma abertura ja em andamento.
            let prev = self.open_until_ms.load(Ordering::Relaxed);
            if open_until > prev {
                self.open_until_ms.store(open_until, Ordering::Relaxed);
                self.trips.fetch_add(1, Ordering::Relaxed);
            }
            // Reseta a janela apos trip pra nao disparar em cascata
            self.window_failures.store(0, Ordering::Relaxed);
            self.window_start_ms.store(now, Ordering::Relaxed);
        }
    }

    /// Registra sucesso (sessao estavel). Atualmente so serve pra reset quando
    /// passamos o threshold mas nao chegamos a abrir — decrementa o contador
    /// pra nao deixar residuo afetando a janela.
    pub fn record_success(&self) {
        if !self.is_active() {
            return;
        }
        // Decrementa com saturacao — nao deixar ir abaixo de zero.
        let cur = self.window_failures.load(Ordering::Relaxed);
        if cur > 0 {
            self.window_failures.fetch_sub(1, Ordering::Relaxed);
        }
    }

    /// Snapshot pra dashboards/logs.
    pub fn status(&self) -> CircuitStatus {
        let now = now_ms();
        let open_until = self.open_until_ms.load(Ordering::Relaxed);
        CircuitStatus {
            active: self.is_active(),
            open: open_until > now,
            open_remaining: Duration::from_millis((open_until - now).max(0) as u64),
            window_failures: self.window_failures.load(Ordering::Relaxed),
            trips: self.trips.load(Ordering::Relaxed),
        }
    }
}

pub struct CircuitStatus {
    pub active: bool,
    pub open: bool,
    pub open_remaining: Duration,
    pub window_failures: u64,
    pub trips: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[tokio::test]
    async fn inactive_breaker_is_noop() {
        let cb = CircuitBreaker::new(0, Duration::from_secs(1), Duration::from_secs(1));
        for _ in 0..1000 {
            cb.record_failure();
        }
        let start = Instant::now();
        cb.wait_if_open().await;
        assert!(
            start.elapsed() < Duration::from_millis(20),
            "inativo nao deve dormir"
        );
        assert_eq!(cb.status().trips, 0);
    }

    #[tokio::test]
    async fn trips_after_threshold() {
        let cb = CircuitBreaker::new(3, Duration::from_secs(10), Duration::from_millis(100));
        cb.record_failure();
        cb.record_failure();
        assert!(!cb.status().open);
        cb.record_failure(); // 3a falha trip
        assert!(cb.status().open);
        assert_eq!(cb.status().trips, 1);

        let start = Instant::now();
        cb.wait_if_open().await;
        assert!(start.elapsed() >= Duration::from_millis(90));
    }

    #[tokio::test]
    async fn window_resets_after_expiry() {
        let cb = CircuitBreaker::new(3, Duration::from_millis(50), Duration::from_secs(1));
        cb.record_failure();
        cb.record_failure();
        tokio::time::sleep(Duration::from_millis(80)).await;
        cb.record_failure(); // janela expirou, conta como 1
        cb.record_failure(); // 2
        assert!(
            !cb.status().open,
            "breaker nao deveria abrir apos janela reset"
        );
    }

    #[tokio::test]
    async fn for_fleet_size_small_is_inactive() {
        let cb = CircuitBreaker::for_fleet_size(10);
        assert!(!cb.is_active());
    }

    #[tokio::test]
    async fn for_fleet_size_large_is_active() {
        let cb = CircuitBreaker::for_fleet_size(300);
        assert!(cb.is_active());
    }
}
