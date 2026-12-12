# Planar edge curves and the shape archive

OCCT can project a 3D edge onto a plane when the edge has no stored curve in the
face's parameter space (pcurve). A downstream fillet or chamfer can request that
projection many times while establishing face tangency.

On OCCT 8.0.1, a 40 × 30 × 20 mm box from `BRepPrimAPI_MakeBox` had a stored
pcurve on all 24 planar face-edge uses. A prism raised from a rectangular wire on
an explicit plane had none. Storing the pcurves on the profile face before the
sweep covered eight uses on the result. Visiting every planar result face covered
all 24. Count with `BRep_Tool::CurveOnSurface(edge, face, first, last, &isStored)`
for each edge of each planar face. Shared edges occur once per incident face.

| All 12 edges, native operation only | Primitive | Profile and prism | Prism with 24 stored pcurves |
| --- | ---: | ---: | ---: |
| Fillet R2 | 2.48 ms | 8.16 ms | 2.63 ms |
| Symmetric chamfer 2 mm | 2.39 ms | 8.38 ms | 2.52 ms |

These are medians of nine fresh processes per case on Apple Silicon in a release
build with static OCCT. Box construction and process startup were outside the
edge-operation timer. The tool order alternated between samples.

The product box retained its volume (24,000 mm³), area (5,200 mm²), bounds, six
faces, twelve edges, eight vertices and semantic names in the experiment.
Storing the pcurves grew its plain shape blob from 2,351 to 3,605 bytes and its
named feature blob from 2,603 to 3,857 bytes. Both include the 48-byte product
envelope. The extra bytes are present in the BinTools payload with triangulation
and normals disabled. The bridge source fingerprint already participates in the
kernel cache key.

The measurements describe an experimental representation. Shipping it requires a
decision on the archive contract and a wider geometry and export comparison.
