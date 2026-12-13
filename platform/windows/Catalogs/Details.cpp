#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    hstring MainWindow::FormatCatalogPackageDetails(JsonObject const& result) const
    {
        auto const package = result.GetNamedObject(L"package", nullptr);
        if (!package)
        {
            return Text(L"CatalogPackageDetailsUnavailableStatus");
        }

        std::wstring details;
        auto append = [&details](hstring const& line)
        {
            if (!details.empty())
            {
                details += L"\n";
            }
            details += line.c_str();
        };
        auto freshness_text = [this](std::string const& freshness)
        {
            if (freshness == "fresh") return Text(L"CatalogFreshnessFresh");
            if (freshness == "stale") return Text(L"CatalogFreshnessStale");
            if (freshness == "clock-skew") return Text(L"CatalogFreshnessClockSkew");
            if (freshness == "missing") return Text(L"CatalogFreshnessMissing");
            return Text(L"CatalogFreshnessUnknown");
        };
        auto const origin = Utf8(result.GetNamedString(L"origin", L""));
        auto const catalog_id = Utf8(result.GetNamedString(L"catalog_id", L""));
        auto origin_text = origin == "included" ? Text(L"CatalogOriginIncluded")
            : origin == "user-added" ? Text(L"CatalogOriginUserAdded") : Text(L"CatalogOriginUnknown");
        append(Text(L"CatalogPackageNameLabel") + L": " + package.GetNamedString(L"name", L""));
        append(Text(L"CatalogPackageIdLabel") + L": " + package.GetNamedString(L"id", L""));
        append(Text(L"CatalogAuthorLabel") + L": " + package.GetNamedString(L"author", L""));
        append(Text(L"CatalogSourceLabel") + L": " + result.GetNamedString(L"catalog_name", L""));
        append(Text(L"CatalogSourceIdLabel") + L": " + FromUtf8(catalog_id));
        auto const source = std::find_if(m_catalogs.begin(), m_catalogs.end(), [&catalog_id](auto const& candidate)
        {
            return candidate.id == catalog_id;
        });
        if (source != m_catalogs.end())
        {
            append(Text(L"CatalogSourceUrlLabel") + L": " + FromUtf8(source->index_url));
        }
        append(Text(L"CatalogProvenanceLabel") + L": " + origin_text);
        append(Text(L"CatalogFreshnessLabel") + L": " + freshness_text(Utf8(result.GetNamedString(L"freshness", L"missing"))));
        if (origin == "user-added")
        {
            append(Text(L"CatalogUntrustedNotice"));
        }
        append(L"");
        append(Text(L"CatalogDescriptionLabel") + L":");
        append(package.GetNamedString(L"description", L""));
        auto const readme = package.GetNamedValue(L"readme_url", nullptr);
        if (readme && readme.ValueType() == JsonValueType::String)
        {
            append(Text(L"CatalogReadmeLabel") + L": " + readme.GetString());
        }

        auto append_string_array = [&append](JsonObject const& object, wchar_t const* name, hstring const& label)
        {
            auto const values = TryGetArray(object, name);
            if (!values || values->Size() == 0)
            {
                return;
            }
            std::wstring joined;
            for (std::uint32_t index = 0; index < values->Size(); ++index)
            {
                auto const value = values->GetAt(index);
                if (value.ValueType() != JsonValueType::String)
                {
                    continue;
                }
                if (!joined.empty())
                {
                    joined += L", ";
                }
                joined += value.GetString().c_str();
            }
            if (!joined.empty())
            {
                append(label + L": " + hstring(joined));
            }
        };

        append(Text(L"CatalogReleasesHeading"));
        auto const releases = TryGetArray(package, L"releases");
        if (releases)
        {
            for (std::uint32_t release_index = 0; release_index < releases->Size(); ++release_index)
            {
                auto const release_value = releases->GetAt(release_index);
                if (release_value.ValueType() != JsonValueType::Object)
                {
                    continue;
                }
                auto const release = release_value.GetObject();
                append(Text(L"CatalogVersionLabel") + L" " + release.GetNamedString(L"version", L""));
                auto const notes = release.GetNamedString(L"release_notes", L"");
                if (!notes.empty())
                {
                    append(Text(L"CatalogReleaseNotesLabel") + L":");
                    append(notes);
                }

                if (auto const preview = TryGetObject(release, L"resolution_preview"))
                {
                    auto const status = preview.GetNamedString(L"status", L"not-evaluated");
                    auto const status_label = status == L"ready" ? Text(L"CatalogResolutionReady")
                        : status == L"blocked" ? Text(L"CatalogResolutionBlocked")
                        : Text(L"CatalogResolutionNotEvaluated");
                    append(Text(L"CatalogResolutionPreviewLabel") + L": " + status_label);
                    auto const planned_packages = TryGetArray(preview, L"packages");
                    if (planned_packages)
                    {
                        for (std::uint32_t index = 0; index < planned_packages->Size(); ++index)
                        {
                            auto const planned_value = planned_packages->GetAt(index);
                            if (planned_value.ValueType() != JsonValueType::Object)
                            {
                                continue;
                            }
                            auto const planned = planned_value.GetObject();
                            auto const freshness = planned.GetNamedString(L"catalog_freshness", L"unknown");
                            auto const freshness_label = freshness == L"fresh" ? Text(L"CatalogCacheFresh")
                                : freshness == L"stale" ? Text(L"CatalogCacheStale")
                                : freshness == L"clock-skew" ? Text(L"CatalogCacheClockSkew")
                                : freshness == L"missing" ? Text(L"CatalogCacheMissing")
                                : Text(L"CatalogCacheUnknown");
                            append(hstring(L"• ") + planned.GetNamedString(L"package_id", L"")
                                + L" · " + planned.GetNamedString(L"version", L"")
                                + L" · " + planned.GetNamedString(L"catalog_id", L"")
                                + L" · " + Text(L"CatalogResolutionCacheState") + L" " + freshness_label);
                        }
                    }
                    auto const error_code = preview.GetNamedString(L"error_code", L"");
                    auto const package_id = preview.GetNamedString(L"package_id", L"");
                    auto const conflicting_package_id = preview.GetNamedString(L"conflicting_package_id", L"");
                    if (error_code == L"catalog-invalid")
                    {
                        append(Text(L"CatalogResolutionErrorCatalogInvalid"));
                    }
                    else if (error_code == L"catalog-unavailable")
                    {
                        append(Text(L"CatalogResolutionErrorCatalogUnavailable"));
                    }
                    else if (error_code == L"package-not-found" || error_code == L"version-not-found")
                    {
                        append(Text(L"CatalogResolutionErrorPackageUnavailable"));
                    }
                    else if (error_code == L"dependency-missing")
                    {
                        append(Text(L"CatalogResolutionErrorDependencyMissing") + L" " + package_id);
                    }
                    else if (error_code == L"dependency-version-unavailable")
                    {
                        append(Text(L"CatalogResolutionErrorDependencyVersion") + L" " + package_id);
                    }
                    else if (error_code == L"dependency-source-ambiguous")
                    {
                        append(Text(L"CatalogResolutionErrorAmbiguousSource") + L" " + package_id);
                    }
                    else if (error_code == L"package-conflict")
                    {
                        append(Text(L"CatalogResolutionErrorConflict") + L" " + package_id + L" · " + conflicting_package_id);
                    }
                    else if (error_code == L"dependency-cycle")
                    {
                        append(Text(L"CatalogResolutionErrorCycle") + L" " + package_id);
                    }
                    else if (error_code == L"search-limit")
                    {
                        append(Text(L"CatalogResolutionErrorSearchLimit"));
                    }
                    else if (error_code == L"preview-limit")
                    {
                        append(Text(L"CatalogResolutionErrorPreviewLimit"));
                    }
                    append(Text(L"CatalogResolutionScopeNotice"));
                }

                auto const dependencies = TryGetArray(release, L"dependencies");
                if (dependencies && dependencies->Size() > 0)
                {
                    append(Text(L"CatalogDependenciesLabel") + L":");
                    for (std::uint32_t index = 0; index < dependencies->Size(); ++index)
                    {
                        auto const value = dependencies->GetAt(index);
                        if (value.ValueType() != JsonValueType::Object)
                        {
                            continue;
                        }
                        auto const dependency = value.GetObject();
                        append(hstring(L"• ") + dependency.GetNamedString(L"package_id", L"") + L" "
                            + dependency.GetNamedString(L"version_requirement", L""));
                    }
                }

                auto const conflicts = TryGetArray(release, L"conflicts");
                if (conflicts && conflicts->Size() > 0)
                {
                    append(Text(L"CatalogConflictsLabel") + L":");
                    for (std::uint32_t index = 0; index < conflicts->Size(); ++index)
                    {
                        auto const value = conflicts->GetAt(index);
                        if (value.ValueType() == JsonValueType::String)
                        {
                            append(hstring(L"• ") + value.GetString());
                        }
                    }
                }

                auto const targets = TryGetArray(release, L"targets");
                if (targets && targets->Size() > 0)
                {
                    append(Text(L"CatalogTargetsLabel") + L":");
                    for (std::uint32_t index = 0; index < targets->Size(); ++index)
                    {
                        auto const value = targets->GetAt(index);
                        if (value.ValueType() != JsonValueType::Object)
                        {
                            continue;
                        }
                        auto const target = value.GetObject();
                        auto const game_id = target.GetNamedString(L"game_id", L"");
                        auto const os = target.GetNamedString(L"operating_system", L"");
                        auto const architecture = target.GetNamedString(L"architecture", L"");
                        append(hstring(L"• ") + Text(L"CatalogGameTargetLabel") + L": " + game_id + L" · " + os + L" · " + architecture);
                        append_string_array(target, L"game_builds", Text(L"CatalogGameBuildsLabel"));
                        append_string_array(target, L"runtimes", Text(L"CatalogRuntimesLabel"));
                    }
                }

                auto const artifacts = TryGetArray(release, L"artifacts");
                if (artifacts && artifacts->Size() > 0)
                {
                    append(Text(L"CatalogArtifactsLabel") + L":");
                    for (std::uint32_t index = 0; index < artifacts->Size(); ++index)
                    {
                        auto const value = artifacts->GetAt(index);
                        if (value.ValueType() != JsonValueType::Object)
                        {
                            continue;
                        }
                        auto const artifact = value.GetObject();
                        append(hstring(L"• ") + artifact.GetNamedString(L"filename", L""));
                        append(hstring(L"  ") + Text(L"CatalogArtifactPlatformLabel") + L": "
                            + artifact.GetNamedString(L"operating_system", L"") + L" · "
                            + artifact.GetNamedString(L"architecture", L""));
                        append(hstring(L"  ") + Text(L"CatalogArtifactSizeLabel") + L": "
                            + to_hstring(artifact.GetNamedNumber(L"size_bytes", 0)));
                        append(hstring(L"  ") + Text(L"CatalogArtifactHashLabel") + L": "
                            + artifact.GetNamedString(L"sha256", L""));
                        append(hstring(L"  ") + Text(L"CatalogArtifactUrlLabel") + L": "
                            + artifact.GetNamedString(L"download_url", L""));
                    }
                }
                if (release_index + 1 < releases->Size())
                {
                    append(L"");
                }
            }
        }
        return hstring(details);
    }
}
