// SPDX-License-Identifier: MIT
#pragma once

#include "step_identity.hpp"

#include <STEPConstruct_UnitContext.hxx>
#include <StepBasic_ConversionBasedUnit.hxx>
#include <StepBasic_ConversionBasedUnitAndLengthUnit.hxx>
#include <StepBasic_ConversionBasedUnitAndMassUnit.hxx>
#include <StepBasic_DerivedUnit.hxx>
#include <StepBasic_DerivedUnitElement.hxx>
#include <StepBasic_MeasureWithUnit.hxx>
#include <StepBasic_NamedUnit.hxx>
#include <StepBasic_SiUnit.hxx>
#include <StepBasic_SiUnitAndLengthUnit.hxx>
#include <StepBasic_SiUnitAndMassUnit.hxx>
#include <StepBasic_Unit.hxx>
#include <StepRepr_DescriptiveRepresentationItem.hxx>
#include <StepRepr_MeasureRepresentationItem.hxx>
#include <StepRepr_PropertyDefinition.hxx>
#include <StepRepr_PropertyDefinitionRepresentation.hxx>
#include <StepRepr_Representation.hxx>
#include <TCollection_HAsciiString.hxx>
#include <cmath>
#include <map>
#include <string>

namespace ferritecad {

struct StepMaterial {
  std::string name;
  double density_kg_m3 = 0.;
};

inline std::string lower_text(const Handle(TCollection_HAsciiString) &text) {
  if (text.IsNull()) return {};
  TCollection_AsciiString copy = text->String();
  copy.LowerCase();
  return copy.ToCString();
}

// The size of a unit in grams or metres, or 0 if it is neither.
inline double step_unit_size(const Handle(StepBasic_NamedUnit) &unit, bool mass) {
  if (const auto si = Handle(StepBasic_SiUnit)::DownCast(unit)) {
    if (si->Name() != (mass ? StepBasic_sunGram : StepBasic_sunMetre)) return 0.;
    return si->HasPrefix() ? STEPConstruct_UnitContext::ConvertSiPrefix(si->Prefix()) : 1.;
  }
  // A pound states its size in kilograms, an inch in millimetres.
  const auto derived = Handle(StepBasic_ConversionBasedUnit)::DownCast(unit);
  if (derived.IsNull()) return 0.;
  const auto factor = Handle(StepBasic_MeasureWithUnit)::DownCast(derived->ConversionFactor());
  if (factor.IsNull()) return 0.;
  const auto base = Handle(StepBasic_SiUnit)::DownCast(factor->UnitComponent().NamedUnit());
  return base.IsNull() ? 0. : factor->ValueComponent() * step_unit_size(base, mass);
}

// Kilograms per cubic metre in one unit of the file, or 0 if it is no density.
// OCCT has written the powers of its own unit wrongly for years, so only the
// two units count, not the exponents.
inline double step_density_size(const StepBasic_Unit &unit) {
  if (unit.IsNull()) return 0.;
  const auto derived = unit.DerivedUnit();
  if (derived.IsNull()) return 0.;
  double grams = 0., metres = 0.;
  for (int i = 1; i <= derived->NbElements(); ++i) {
    const auto element = derived->ElementsValue(i);
    if (element.IsNull()) return 0.;
    const auto &named = element->Unit();
    if (named.IsNull()) return 0.;
    const bool mass = named->IsKind(STANDARD_TYPE(StepBasic_SiUnitAndMassUnit)) ||
                      named->IsKind(STANDARD_TYPE(StepBasic_ConversionBasedUnitAndMassUnit));
    const bool length = named->IsKind(STANDARD_TYPE(StepBasic_SiUnitAndLengthUnit)) ||
                        named->IsKind(STANDARD_TYPE(StepBasic_ConversionBasedUnitAndLengthUnit));
    double &size = mass ? grams : metres;
    if (mass == length || size != 0.) return 0.;
    size = step_unit_size(named, mass);
  }
  if (!(grams > 0.) || !(metres > 0.)) return 0.;
  const double per_metre = 1. / metres;
  return grams * 1.e-3 * (per_metre * per_metre * per_metre);
}

// Materials by definition key. Only a "material property" describes one. The
// reader in OCCT 8.0.2 takes any text of a product for the name and any
// measure for the density, such as the author and a validation volume, and it
// leaves out the prefix of a kilogram.
inline std::map<std::string, StepMaterial> step_materials(
    const Handle(StepData_StepModel) &model) {
  std::map<std::string, StepMaterial> found;
  if (model.IsNull()) return found;
  for (int i = 1; i <= model->NbEntities(); ++i) {
    const auto link =
        Handle(StepRepr_PropertyDefinitionRepresentation)::DownCast(model->Value(i));
    if (link.IsNull()) continue;
    const auto property = link->Definition().PropertyDefinition();
    const auto values = link->UsedRepresentation();
    if (property.IsNull() || values.IsNull() || values->Items().IsNull() ||
        lower_text(property->Name()) != "material property") continue;
    const auto product = property->Definition().ProductDefinition();
    if (product.IsNull()) continue;
    auto &material = found[definition_key(model->IdentLabel(product))];
    const auto kind = lower_text(values->Name());
    for (int item = 1; item <= values->NbItems(); ++item) {
      const auto value = values->ItemsValue(item);
      if (const auto text = Handle(StepRepr_DescriptiveRepresentationItem)::DownCast(value)) {
        if (!material.name.empty() && kind != "material name") continue;
        const auto &name = text->Name();
        const auto &shown = !name.IsNull() && name->Length() ? name : text->Description();
        if (!shown.IsNull()) material.name = shown->ToCString();
      } else if (const auto number = Handle(StepRepr_MeasureRepresentationItem)::DownCast(value)) {
        if (number->Measure().IsNull() ||
            (kind != "density" &&
             lower_text(number->Name()).find("density") == std::string::npos)) continue;
        material.density_kg_m3 = number->Measure()->ValueComponent() *
                                 step_density_size(number->Measure()->UnitComponent());
      }
    }
  }
  return found;
}

} // namespace ferritecad
