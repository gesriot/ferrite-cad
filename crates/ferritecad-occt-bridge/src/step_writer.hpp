// SPDX-License-Identifier: MIT
#pragma once
#include "shape_session.hpp"
#include <APIHeaderSection_MakeHeader.hxx>
#include <Message.hxx>
#include <Quantity_Color.hxx>
#include <STEPCAFControl_Reader.hxx>
#include <STEPCAFControl_Writer.hxx>
#include <XCAFDoc_MaterialTool.hxx>
#include <XCAFDoc.hxx>
#include <TDataStd_TreeNode.hxx>
#include <StepBasic_DerivedUnit.hxx>
#include <StepBasic_DerivedUnitElement.hxx>
#include <StepBasic_SiUnitAndLengthUnit.hxx>
#include <StepBasic_SiUnitAndMassUnit.hxx>
#include <StepData_StepModel.hxx>
#include <StepRepr_NextAssemblyUsageOccurrence.hxx>
#include <StepRepr_RepresentationContext.hxx>
#include <StepVisual_MechanicalDesignGeometricPresentationRepresentation.hxx>
#include <TDataStd_Name.hxx>
#include <TDocStd_Document.hxx>
#include <XCAFDoc_DocumentTool.hxx>
#include <XCAFDoc_ColorTool.hxx>
#include <XCAFDoc_ShapeTool.hxx>
#include <algorithm>
#include <mutex>
#include <sstream>
#include <stdexcept>
#include <string>

namespace ferritecad {
// Readers and writers share XDE and the default messenger. Keep transfer
// and document teardown under one lock. Progress output would corrupt JSON.
static std::mutex &step_mutex() {
  static std::mutex lock;
  static std::once_flag quiet;
  std::call_once(quiet, [] { Message::DefaultMessenger()->ChangePrinters().Clear(); });
  return lock;
}

static UnitsMethods_LengthUnit step_unit(const std::string &unit) {
  if (unit == "mm") return UnitsMethods_LengthUnit_Millimeter;
  if (unit == "cm") return UnitsMethods_LengthUnit_Centimeter;
  if (unit == "m") return UnitsMethods_LengthUnit_Meter;
  if (unit == "in") return UnitsMethods_LengthUnit_Inch;
  if (unit == "ft") return UnitsMethods_LengthUnit_Foot;
  throw std::runtime_error("unknown STEP length unit");
}

// STEPCAF registers presentation roots by iterating a shape hash map.
// Revisit them in geometry order, following references so a shared style
// is numbered once, under the first product that uses it.
static void stabilise_entities(const Handle(StepData_StepModel) &model) {
  using Presentation = StepVisual_MechanicalDesignGeometricPresentationRepresentation;
  std::vector<std::pair<int, Handle(Presentation)>> roots;
  int first = 0;
  int ordinal = 0;
  for (int i = 1; i <= model->NbEntities(); ++i) {
    // OCCT 8.0.2 writes the g/cm³ density value with exponents 3 on
    // grams and 2 on centimetres. Its own reader ignores the powers.
    const auto derived = Handle(StepBasic_DerivedUnit)::DownCast(model->Value(i));
    if (!derived.IsNull() && derived->NbElements() == 2) {
      auto mass = derived->ElementsValue(1), length = derived->ElementsValue(2);
      if (!mass.IsNull() && !length.IsNull() && !mass->Unit().IsNull() &&
          !length->Unit().IsNull() && mass->Exponent() == 3 && length->Exponent() == 2 &&
          mass->Unit()->IsKind(STANDARD_TYPE(StepBasic_SiUnitAndMassUnit)) &&
          length->Unit()->IsKind(STANDARD_TYPE(StepBasic_SiUnitAndLengthUnit))) {
        mass->SetExponent(1);
        length->SetExponent(-3);
      }
    }
    // The default occurrence ID counts uses across the entire process.
    // Give each file its own sequence, without changing occurrence names.
    const auto usage = Handle(StepRepr_NextAssemblyUsageOccurrence)::DownCast(model->Value(i));
    if (!usage.IsNull()) {
      usage->SetId(new TCollection_HAsciiString(std::to_string(++ordinal).c_str()));
    }
    const auto root = Handle(Presentation)::DownCast(model->Value(i));
    if (root.IsNull()) continue;
    if (!first) first = i;
    roots.emplace_back(model->Number(root->ContextOfItems()), root);
  }
  if (roots.size() < 2) return;
  std::sort(roots.begin(), roots.end(),
            [](const auto &a, const auto &b) { return a.first < b.first; });

  std::vector<Handle(Standard_Transient)> entities;
  for (int i = 1; i <= model->NbEntities(); ++i) entities.push_back(model->Value(i));
  model->ClearEntities();
  for (int i = 1; i < first; ++i) model->AddEntity(entities[i - 1]);
  for (const auto &root : roots) model->AddWithRefs(root.second);
  for (const auto &entity : entities)
    if (!model->Number(entity)) model->AddEntity(entity);
}

static std::vector<uint8_t> write_step(const FcOcctSession &session,
                                       const FcOcctStepProduct *products, size_t count,
                                       const FcOcctStepSource *sources, size_t imports,
                                       const char *unit, const char *timestamp, const char *system) {
  // The document is private to this transfer. Registering it with the
  // application would keep a reference beyond this call.
  Handle(TDocStd_Document) doc = new TDocStd_Document("BinXCAF");
  for (size_t i = 0; i < imports; ++i) {
    const auto &source = sources[i];
    if (!source.bytes || !source.length) throw std::runtime_error("empty STEP input");
    std::istringstream input(
        std::string(reinterpret_cast<const char *>(source.bytes), source.length));
    STEPCAFControl_Reader reader;
    if (reader.ReadStream("memory", input) != IFSelect_RetDone || !reader.Transfer(doc))
      throw std::runtime_error("could not transfer the stored STEP assembly");
  }
  const auto shapes = XCAFDoc_DocumentTool::ShapeTool(doc->Main());
  const auto colours = XCAFDoc_DocumentTool::ColorTool(doc->Main());
  std::vector<TDF_Label> labels;
  bool assembly = false;
  for (size_t i = 0; i < count; ++i) {
    const auto &part = products[i];
    TDF_Label label;
    if (part.shape) {
      const auto found = session.shapes.find(part.shape);
      if (found == session.shapes.end()) throw std::runtime_error("missing STEP shape");
      // Native compounds are individual products, never anonymous assemblies.
      label = shapes->AddShape(found->second.shape, false);
    } else {
      label = shapes->NewShape();
    }
    if (label.IsNull() || !part.name) throw std::runtime_error("missing STEP product");
    TDataStd_Name::Set(label, TCollection_ExtendedString(part.name, true));
    if (part.material && part.density_kg_m3 > 0) {
      auto materials = XCAFDoc_DocumentTool::MaterialTool(doc->Main());
      materials->SetMaterial(label, new TCollection_HAsciiString(part.material),
        new TCollection_HAsciiString(""), part.density_kg_m3 / 1000.,
        new TCollection_HAsciiString("density"), new TCollection_HAsciiString("g/cm^3"));
    }
    labels.push_back(label);
    if (part.parent != SIZE_MAX) {
      if (part.parent >= i || !part.instance) throw std::runtime_error("invalid STEP parent");
      assembly = true;
      const auto &m = part.placement;
      gp_Trsf t;
      t.SetValues(m[0],m[1],m[2],m[3],m[4],m[5],m[6],m[7],m[8],m[9],m[10],m[11]);
      label = shapes->AddComponent(labels[part.parent], label, TopLoc_Location(t));
      TDataStd_Name::Set(label, TCollection_ExtendedString(part.instance, true));
    }
    const auto &c = part.colour;
    if (c[0] >= 0)
      colours->SetColor(label, Quantity_Color(c[0], c[1], c[2], Quantity_TOC_RGB), XCAFDoc_ColorSurf);
  }
  if (assembly) shapes->UpdateAssemblies();

  DESTEP_Parameters parameters;
  parameters.WriteSchema = DESTEP_Parameters::WriteMode_StepSchema_AP214IS;
  parameters.WriteUnit = step_unit(unit);
  parameters.WriteTessellated = DESTEP_Parameters::RWMode_Tessellated_Off;
  STEPCAFControl_Writer writer;
  writer.SetMaterialMode(true);
  if ((count || imports) && !writer.Transfer(doc, parameters))
    throw std::runtime_error("could not transfer the model to STEP");
  const auto model = writer.ChangeWriter().Model();
  stabilise_entities(model);
  // With every Body omitted there is no transfer to initialise the header.
  // Keep a valid exchange structure with no invented product.
  if (!model->NbEntities()) APIHeaderSection_MakeHeader().Apply(model);
  APIHeaderSection_MakeHeader header(model);
  Handle(TCollection_HAsciiString) empty = new TCollection_HAsciiString("");
  header.SetName(empty);
  header.SetTimeStamp(new TCollection_HAsciiString(timestamp));
  header.SetAuthorValue(1, empty);
  header.SetOrganizationValue(1, empty);
  header.SetPreprocessorVersion(empty);
  header.SetOriginatingSystem(new TCollection_HAsciiString(system));
  header.SetAuthorisation(empty);
  std::ostringstream output;
  if (writer.WriteStream(output) != IFSelect_RetDone || !output)
    throw std::runtime_error("could not write STEP data");
  const auto text = output.str();
  return {text.begin(), text.end()};
}
} // namespace ferritecad
