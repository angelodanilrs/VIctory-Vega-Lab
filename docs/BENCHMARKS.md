# Benchmarks

All values are controlled repository-authored synthetic fixtures on physical Radeon Vega 7 adapter `1002:1638`. They are not frame times or predictions for any other application.

## Synthetic scalability executor

Phase 6 and Phase 6.1 used the same deterministic all-visible workloads. The report records one warm-up and five measured runs. Phase 6.1 added a hierarchical prefix scan and pooled buffers. Total GPU time spans compute through draw; CPU record/submit excludes resource and PSO setup. Capacity is logical pooled buffer capacity, not measured resident VRAM.

| Meshlets | Phase 6 total GPU median (us) | Phase 6.1 compute median (us) | Phase 6.1 draw median (us) | Phase 6.1 total GPU median / worst (us) | CPU record/submit median (us) | Pooled capacity |
|---:|---:|---:|---:|---:|---:|---:|
| 2 | 37.640 | 16.320 | 4.680 | 33.960 / 34.640 | 222.300 | 844 B |
| 16 | 63.680 | 41.800 | 4.960 | 59.840 / 60.320 | 196.600 | 6,332 B |
| 64 | 133.840 | 58.120 | 6.080 | 77.320 / 77.480 | 186.600 | 25,148 B |
| 256 | 279.340 | 66.160 | 13.600 | 91.520 / 91.640 | 184.800 | 100,412 B |
| 1,024 | 543.440 | 70.240 | 23.240 | 105.280 / 105.440 | 198.300 | 401,540 B |
| 4,096 | 1,016.680 | 120.000 | 64.520 | 197.440 / 198.440 | 190.500 | 1,606,052 B |
| 8,192 | — | 183.400 | 118.920 | 315.240 / 316.360 | 177.700 | 3,212,068 B |
| 16,384 | — | 336.000 | 163.560 | 512.680 / 517.960 | 197.700 | 6,424,100 B |
| 32,768 | — | 573.440 | 167.520 | 744.160 / 797.960 | 181.600 | 12,848,164 B |

At 4,096 meshlets the synthetic total median changed from 1,016.680 us to 197.440 us, an 80.6% reduction for that test workload. The standalone pool was test-thread-local. Setup and some synchronization costs were outside timing brackets.

![Synthetic 4,096 meshlet timing comparison](assets/benchmark-phase6.svg)

## Application-owned two-meshlet fixture

The Phase 10.3.3 application-owned fixture measured seven scenario runs. Reported median compute/cull/scan/scatter/argument generation was 4.64 us (range 1.12–5.16 us); median indirect drawing was 7.12 us (range 1.60–10.16 us). Logical output capacity was 140 bytes. D3D12 allocation information was 196,608 bytes across three committed output resources. These short intervals excluded some setup and transitions and were not a repeated performance study.

A later Phase 10 consolidation observed one-run compute and indirect-draw samples of 3.56–5.84 us and 4.80–10.44 us. A Phase 11 regression invocation recorded 5.84 us and 10.68 us. These observations are kept separate from the Phase 10.3.3 measurements.

## Interpretation limits

- Synthetic scaling and application-owned fixture results use different workloads and timing boundaries.
- Logical buffer capacity is not allocated or resident GPU memory.
- WARP is a correctness reference and its timings are not compared as target performance.
- No figure predicts application frame rate, game FPS, or compatibility beyond the named fixture.
- The Microsoft sample-specific executor has separate measurements and is not mixed into these tables.

Source measurements: `PHASE6_1_VEGA_BACKEND_OPTIMIZATION_REPORT.md` and `PHASE10_FINAL_VALIDATION_REPORT.md` in the preserved development history.