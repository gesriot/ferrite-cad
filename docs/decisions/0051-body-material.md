<!-- SPDX-License-Identifier: MIT -->
# 51. Material and mass of a Body

**Status** proposed.

A Body may carry a material name and a positive, finite density in kg/m³.
Store the value with the name so that later changes to the preset list cannot
alter an existing document. Absence means unknown density. Omit the field for
this case, preserving the original payload and its digest.

[Move](0046-body-motion-and-splitting.md) and Split keep the material of their
Body. A Copy takes a snapshot of the source Body's material at creation, even
when its geometry follows the source. It can then receive a separate material.
[Combine](0041-combine-bodies.md) uses the target material throughout its
result. A retained tool keeps its own material. A consumed tool contributes
no separate mass. This is a uniform material model, including for a union.

On STEP export, write the material on the product definition with its density
in g/cm³, independent of the file length unit. On import, retain the material
with the definition. Creating a Body from an occurrence copies the material
and converts the density to kg/m³. A name alone cannot establish a density.

Read the material from the file itself. Only a property called "material
property" describes one, and its density needs a unit of mass and a unit of
length. The reader in OCCT 8.0.2 takes any text of a product for the name and
any measure for the density. A part with an author and a validation volume
became 576 t of "Author", and steel in kg/m³ weighed a thousandth. An odd
name or density leaves the part without a material and never stops the import.

Use signed solid integrals of the displayed shape, including inner shells and
disconnected solids. The centre is in document coordinates. Report the moments
about axes parallel to X, Y and Z through that centre. For a group use the
mass-weighted centre and the parallel axis theorem. Count each displayed
Body once, including copies. Leave the total unavailable when a contributing
Body has no density or no valid result. An earlier fallback after a failed
feature cannot stand in for the missing result.

Store no derived mass in the file. The kernel integrates in mm. Multiplying
mm³ by kg/m³ and 10⁻⁹ yields kg. The same factor converts the geometric
inertia in mm⁵ to kg·mm². Display conversion is independent of the model.
