# Changelog

## 1.9.0-alpha.3

- Export authored screw-driven assemblies as AP242 Part 21 STEP with geometry and kinematics, or as STEP geometry with an Inventor iLogic adapter.
- Animate additional rigid subassemblies in offline viewers by interpolating sampled poses. The viewer uses exact motion relationships where it can derive them.
- Preserve analytical STEP trim geometry in more turned and fabricated parts. Regression cases cover offset bores, intersecting cones, tube copes, and double-mitred box section.
- Release builds target Windows x86-64. Receiving-application tests for Inventor motion and the SolidWorks 2021 scan handoff are pending.
