//! Bounded FIFO for the WK14 experiment. Only the oldest ticket is waited
//! on, even when a newer map callback has already fired.
use super::GpuError;
use crate::{Batch, Pair, bench::stream::Stats};
use std::{collections::VecDeque, time::Instant};

struct Issued<T> {
    ticket: T,
    count: usize,
    upload: u64,
}

trait Driver {
    type Ticket;
    type Record;
    fn submit(&mut self, slot: usize, pairs: &[Pair<'_>])
    -> Result<Issued<Self::Ticket>, GpuError>;
    fn read(&mut self, ticket: Self::Ticket, out: &mut Vec<Self::Record>) -> Result<(), GpuError>;
    fn buffer_bytes(&self) -> u64;
}

struct Chunk<T> {
    issued: Issued<T>,
    batch: usize,
    last: bool,
    started: Instant,
}

fn pump<D: Driver>(
    driver: &mut D,
    batches: &[Batch<'_>],
    depth: usize,
    mut deliver: impl FnMut(usize, Vec<D::Record>) -> Result<(), String>,
) -> Result<Stats, String> {
    if !matches!(depth, 1 | 2) {
        return Err("stream depth must be one or two".into());
    }
    let mut stats = Stats::default();
    let mut queue = VecDeque::with_capacity(depth);
    let mut records = Vec::new();
    let mut outstanding = 0;
    let mut slot = 0;
    let mut retire = |driver: &mut D, chunk: Chunk<D::Ticket>, stats: &mut Stats| {
        let before = records.len();
        driver
            .read(chunk.issued.ticket, &mut records)
            .map_err(|e| e.to_string())?;
        if records.len() != before + chunk.issued.count {
            return Err("wrong dispatch result count".to_owned());
        }
        if chunk.last {
            deliver(chunk.batch, std::mem::take(&mut records))?;
            stats
                .batch_ns
                .push(chunk.started.elapsed().as_nanos() as u64);
        }
        Ok(())
    };
    let result = (|| {
        for (index, batch) in batches.iter().enumerate() {
            let mut remaining = batch.pairs.as_slice();
            let started = Instant::now();
            while !remaining.is_empty() {
                let issued = driver.submit(slot, remaining).map_err(|e| e.to_string())?;
                remaining = &remaining[issued.count..];
                outstanding += issued.upload;
                slot = (slot + 1) % depth;
                queue.push_back(Chunk {
                    issued,
                    batch: index,
                    last: remaining.is_empty(),
                    started,
                });
                stats.submissions += 1;
                stats.peak_depth = stats.peak_depth.max(queue.len());
                stats.peak_upload_bytes = stats.peak_upload_bytes.max(outstanding);
                if queue.len() == depth {
                    let oldest = queue.pop_front().unwrap();
                    outstanding -= oldest.issued.upload;
                    retire(driver, oldest, &mut stats)?;
                }
            }
        }
        while let Some(chunk) = queue.pop_front() {
            retire(driver, chunk, &mut stats)?;
        }
        // Slot capacities only grow; include any cached idle slot too.
        stats.peak_buffer_bytes = driver.buffer_bytes();
        Ok(stats)
    })();
    // An error in preparation, submission, readback or recovery aborts the
    // entire sample. Drain earlier/later tickets without publishing results.
    for chunk in queue {
        let _ = driver.read(chunk.issued.ticket, &mut Vec::new());
    }
    result
}

#[cfg(feature = "wfa2")]
use super::{Pending, Transport};

#[cfg(feature = "wfa2")]
impl<R: bytemuck::Pod> Driver for Transport<R> {
    type Ticket = Pending;
    type Record = R;

    fn submit(&mut self, slot: usize, pairs: &[Pair<'_>]) -> Result<Issued<Pending>, GpuError> {
        self.check_device()?;
        let count =
            self.packed
                .fill::<R>(pairs, &self.device.limits(), self.pairs_per_group as usize)?;
        let upload =
            (std::mem::size_of_val(self.packed.inputs.as_slice()) + self.packed.bases.len()) as u64;
        let ticket = self.submit(slot, count, &mut ())?;
        Ok(Issued {
            ticket,
            count,
            upload,
        })
    }

    fn read(&mut self, ticket: Pending, out: &mut Vec<R>) -> Result<(), GpuError> {
        self.readback(ticket, out, &mut ())?;
        self.staging.discard_free_chunks();
        Ok(())
    }

    fn buffer_bytes(&self) -> u64 {
        self.buffers
            .iter()
            .flatten()
            .map(|b| b.inputs.size() + b.bases.size() + b.results.size() + b.readback.size())
            .sum()
    }
}

#[cfg(feature = "wfa2")]
impl<R: bytemuck::Pod> Transport<R> {
    pub(super) fn stream(
        &mut self,
        batches: &[Batch<'_>],
        depth: usize,
        deliver: impl FnMut(usize, Vec<R>) -> Result<(), String>,
    ) -> Result<Stats, String> {
        if batches.iter().any(|batch| batch.pairs.is_empty()) {
            return Err("benchmark streams require nonempty batches".into());
        }
        let mut stats = pump(self, batches, depth, deliver)?;
        stats.packing_bytes = (self.packed.inputs.capacity() * size_of::<super::pack::Input>()
            + self.packed.bases.capacity()) as u64;
        Ok(stats)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[derive(Default)]
    struct Fake {
        busy: [bool; 2],
        calls: usize,
        slots: usize,
        fail_submit: Option<usize>,
        fail_read: Option<usize>,
        callbacks: Vec<(mpsc::Sender<Vec<u32>>, Vec<u32>)>,
        fired: Vec<u32>,
    }

    impl Driver for Fake {
        type Ticket = (usize, usize, mpsc::Receiver<Vec<u32>>);
        type Record = u32;

        fn submit(
            &mut self,
            slot: usize,
            pairs: &[Pair<'_>],
        ) -> Result<Issued<Self::Ticket>, GpuError> {
            assert!(!self.busy[slot], "reused before readback");
            self.calls += 1;
            if self.fail_submit == Some(self.calls) {
                return Err(GpuError::Device("injected submission failure".into()));
            }
            self.busy[slot] = true;
            self.slots = self.slots.max(slot + 1);
            let (send, recv) = mpsc::channel();
            let count = pairs.len().min(2);
            self.callbacks
                .push((send, pairs[..count].iter().map(Pair::id).collect()));
            Ok(Issued {
                ticket: (slot, self.calls, recv),
                count,
                upload: count as u64,
            })
        }

        fn buffer_bytes(&self) -> u64 {
            100 * self.slots as u64
        }

        fn read(
            &mut self,
            (slot, call, recv): Self::Ticket,
            out: &mut Vec<u32>,
        ) -> Result<(), GpuError> {
            assert!(std::mem::take(&mut self.busy[slot]));
            // Deliver newer callbacks first, including the next batch's.
            while let Some((send, ids)) = self.callbacks.pop() {
                self.fired.push(ids[0]);
                send.send(ids).unwrap();
            }
            if self.fail_read == Some(call) {
                return Err(GpuError::Device("injected mapping failure".into()));
            }
            out.extend(recv.try_recv().unwrap());
            Ok(())
        }
    }

    fn inputs() -> Vec<Batch<'static>> {
        [vec![9, 1], vec![8, 6, 4, 2, 0], vec![9]]
            .into_iter()
            .map(|ids| {
                Batch::new(
                    ids.into_iter()
                        .map(|id| Pair::new(id, b"A", b"T").unwrap())
                        .collect(),
                )
                .unwrap()
            })
            .collect()
    }

    #[test]
    fn reversed_callbacks_uneven_splits_and_slot_reuse() {
        let mut driver = Fake::default();
        for depth in [2, 1, 2] {
            let mut actual = vec![];
            let stats = pump(&mut driver, &inputs(), depth, |i, ids| {
                assert_eq!(i, actual.len());
                actual.push(ids);
                Ok(())
            })
            .unwrap();
            assert_eq!(actual, [vec![9, 1], vec![8, 6, 4, 2, 0], vec![9]]);
            assert_eq!(driver.busy, [false; 2]);
            assert_eq!((stats.peak_depth, stats.submissions), (depth, 5));
            assert_eq!(stats.peak_buffer_bytes, 200);
            assert_eq!(stats.peak_upload_bytes, 2 * depth as u64);
            assert_eq!(stats.batch_ns.len(), 3);
        }
        assert_eq!(&driver.fired[..2], &[8, 9]);
    }

    #[test]
    fn failures_drain_accepted_work_and_never_publish_a_partial_batch() {
        for (fail_submit, fail_read) in [
            (Some(1), None),
            (Some(2), None),
            (None, Some(1)),
            (None, Some(3)),
        ] {
            let mut driver = Fake {
                fail_submit,
                fail_read,
                ..Default::default()
            };
            let mut delivered = vec![];
            let error = pump(&mut driver, &inputs(), 2, |_, ids| {
                delivered.push(ids);
                Ok(())
            })
            .err()
            .unwrap();
            assert!(error.contains("injected"));
            assert_eq!(driver.busy, [false; 2]);
            assert!(driver.callbacks.is_empty());
            assert_eq!(delivered.len(), usize::from(fail_read == Some(3)));
            let mut calls = 0;
            pump(&mut driver, &inputs(), 2, |_, _| {
                calls += 1;
                Ok(())
            })
            .unwrap();
            assert_eq!(calls, 3);
        }
    }
}
