#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    void MainWindow::PopulateCatalogDetailPane(JsonObject const& result)
    {
        auto const package = TryGetObject(result, L"package");
        if (!package)
        {
            CatalogDetailTitleText().Text(Text(L"CatalogPackageDetailsUnavailableStatus"));
            return;
        }

        auto const muted_badge_style = LookupStyle(L"WaypointMutedBadgeStyle");
        auto const secondary_style = LookupStyle(L"WaypointSecondaryTextStyle");
        auto const caution_style = LookupStyle(L"WaypointCautionTextStyle");

        auto const name = TryGetString(package, L"name").value_or(hstring{});
        auto const author = TryGetString(package, L"author").value_or(hstring{});
        auto const description = TryGetString(package, L"description").value_or(hstring{});
        auto const catalog_name = TryGetString(result, L"catalog_name").value_or(hstring{});
        auto const format = TryGetString(result, L"format").value_or(hstring{ L"waypoint-v1" });
        auto const origin = TryGetString(result, L"origin").value_or(hstring{});
        auto const freshness = TryGetString(result, L"freshness").value_or(hstring{ L"missing" });
        auto const freshness_label = freshness == L"fresh" ? Text(L"CatalogFreshnessFresh")
            : freshness == L"stale" ? Text(L"CatalogFreshnessStale")
            : freshness == L"clock-skew" ? Text(L"CatalogFreshnessClockSkew")
            : freshness == L"missing" ? Text(L"CatalogFreshnessMissing")
            : Text(L"CatalogFreshnessUnknown");

        CatalogDetailTitleText().Text(name);
        CatalogDetailAuthorText().Text(author + L" · " + catalog_name + L" · " + freshness_label);
        CatalogDetailDescriptionText().Text(description);

        CatalogDetailBadgesPanel().Children().Clear();
        auto add_badge = [&](hstring const& label, bool caution = false)
        {
            Border pill;
            if (muted_badge_style) pill.Style(muted_badge_style);
            TextBlock tb;
            tb.Text(label);
            if (caution && caution_style) tb.Style(caution_style);
            else if (secondary_style) tb.Style(secondary_style);
            pill.Child(tb);
            CatalogDetailBadgesPanel().Children().Append(pill);
        };

        add_badge(format == L"thunderstore-v1"
            ? Text(L"CatalogFormatThunderstoreBadge")
            : Text(L"CatalogFormatWaypointBadge"));
        if (auto const dl = TryGetUnsigned(package, L"downloads"))
        {
            add_badge(FormatCount(Text(L"CatalogDownloadsCountLabel"), *dl));
        }
        if (auto const score = TryGetUnsigned(package, L"rating_score"))
        {
            add_badge(L"★ " + to_hstring(*score));
        }
        if (package.GetNamedBoolean(L"is_deprecated", false))
        {
            add_badge(Text(L"CatalogPackageDeprecatedBadge"), true);
        }
        if (origin == L"user-added")
        {
            add_badge(Text(L"CatalogOriginUserAddedShort"));
        }

        // Categories
        if (auto const categories = TryGetArray(package, L"categories"); categories && categories->Size() > 0)
        {
            std::wstring joined;
            for (std::uint32_t i = 0; i < categories->Size(); ++i)
            {
                if (categories->GetAt(i).ValueType() != JsonValueType::String) continue;
                if (!joined.empty()) joined += L" · ";
                joined += categories->GetStringAt(i).c_str();
            }
            if (!joined.empty())
            {
                CatalogDetailCategoriesText().Text(hstring(joined));
                CatalogDetailCategoriesSection().Visibility(Visibility::Visible);
            }
            else
            {
                CatalogDetailCategoriesSection().Visibility(Visibility::Collapsed);
            }
        }
        else
        {
            CatalogDetailCategoriesSection().Visibility(Visibility::Collapsed);
        }

        // Dependencies for the currently selected release
        CatalogDetailDependenciesList().Children().Clear();
        auto const selected_idx = CatalogPackageVersionCombo().SelectedIndex();
        std::size_t const release_idx = (selected_idx >= 0 && static_cast<std::size_t>(selected_idx) < m_catalog_releases.size())
            ? static_cast<std::size_t>(selected_idx)
            : std::size_t{ 0 };
        bool has_deps{};
        if (release_idx < m_catalog_releases.size())
        {
            if (auto const deps = TryGetArray(m_catalog_releases[release_idx], L"dependencies"))
            {
                for (std::uint32_t i = 0; i < deps->Size(); ++i)
                {
                    if (deps->GetAt(i).ValueType() != JsonValueType::Object) continue;
                    auto const dep = deps->GetObjectAt(i);
                    auto const dep_id = TryGetString(dep, L"package_id").value_or(hstring{});
                    auto const dep_req = TryGetString(dep, L"version_requirement").value_or(hstring{});
                    if (dep_id.empty()) continue;
                    has_deps = true;
                    TextBlock dep_line;
                    dep_line.Text(L"• " + dep_id + (dep_req.empty() ? hstring{} : (L" " + dep_req)));
                    if (secondary_style) dep_line.Style(secondary_style);
                    CatalogDetailDependenciesList().Children().Append(dep_line);
                }
            }
        }
        CatalogDetailDependenciesSection().Visibility(has_deps ? Visibility::Visible : Visibility::Collapsed);

        CatalogTechnicalDetailsText().Text(FormatCatalogTechnicalDetails(result));
    }

    hstring MainWindow::FormatCatalogTechnicalDetails(JsonObject const& result) const
    {
        auto const package = TryGetObject(result, L"package");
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

        auto const origin = Utf8(TryGetString(result, L"origin").value_or(hstring{}));
        auto const catalog_id = Utf8(TryGetString(result, L"catalog_id").value_or(hstring{}));
        append(Text(L"CatalogPackageIdLabel") + L": " + TryGetString(package, L"id").value_or(hstring{}));
        append(Text(L"CatalogSourceIdLabel") + L": " + FromUtf8(catalog_id));
        auto const source = std::find_if(m_catalogs.begin(), m_catalogs.end(), [&catalog_id](auto const& candidate)
        {
            return candidate.id == catalog_id;
        });
        if (source != m_catalogs.end())
        {
            append(Text(L"CatalogSourceUrlLabel") + L": " + FromUtf8(source->index_url));
        }
        if (auto const readme = TryGetString(package, L"readme_url"); readme && !readme->empty())
        {
            append(Text(L"CatalogReadmeLabel") + L": " + *readme);
        }
        if (origin == "user-added")
        {
            append(Text(L"CatalogUntrustedNotice"));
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
                if (!joined.empty()) joined += L", ";
                joined += value.GetString().c_str();
            }
            if (!joined.empty())
            {
                append(label + L": " + hstring(joined));
            }
        };

        auto const releases = TryGetArray(package, L"releases");
        if (releases && releases->Size() > 0)
        {
            append(L"");
            append(Text(L"CatalogReleasesHeading"));
            auto const display_limit = std::min<std::uint32_t>(releases->Size(), 10U);
            for (std::uint32_t release_index = 0; release_index < display_limit; ++release_index)
            {
                auto const release_value = releases->GetAt(release_index);
                if (release_value.ValueType() != JsonValueType::Object) continue;
                auto const release = release_value.GetObject();
                append(Text(L"CatalogVersionLabel") + L" " + TryGetString(release, L"version").value_or(hstring{}));
                if (auto const notes = TryGetString(release, L"release_notes"); notes && !notes->empty())
                {
                    append(Text(L"CatalogReleaseNotesLabel") + L": " + *notes);
                }

                if (auto const preview = TryGetObject(release, L"resolution_preview"))
                {
                    auto const status = TryGetString(preview, L"status").value_or(hstring{ L"not-evaluated" });
                    auto const status_label = status == L"ready" ? Text(L"CatalogResolutionReady")
                        : status == L"blocked" ? Text(L"CatalogResolutionBlocked")
                        : Text(L"CatalogResolutionNotEvaluated");
                    append(Text(L"CatalogResolutionPreviewLabel") + L": " + status_label);
                    if (auto const planned_packages = TryGetArray(preview, L"packages"))
                    {
                        for (std::uint32_t index = 0; index < planned_packages->Size(); ++index)
                        {
                            auto const planned_value = planned_packages->GetAt(index);
                            if (planned_value.ValueType() != JsonValueType::Object) continue;
                            auto const planned = planned_value.GetObject();
                            append(hstring(L"• ") + TryGetString(planned, L"package_id").value_or(hstring{})
                                + L" · " + TryGetString(planned, L"version").value_or(hstring{})
                                + L" · " + TryGetString(planned, L"catalog_id").value_or(hstring{}));
                        }
                    }
                    auto const error_code = TryGetString(preview, L"error_code").value_or(hstring{});
                    auto const pkg_id = TryGetString(preview, L"package_id").value_or(hstring{});
                    auto const conflict_id = TryGetString(preview, L"conflicting_package_id").value_or(hstring{});
                    if (error_code == L"catalog-invalid") append(Text(L"CatalogResolutionErrorCatalogInvalid"));
                    else if (error_code == L"catalog-unavailable") append(Text(L"CatalogResolutionErrorCatalogUnavailable"));
                    else if (error_code == L"package-not-found" || error_code == L"version-not-found") append(Text(L"CatalogResolutionErrorPackageUnavailable"));
                    else if (error_code == L"dependency-missing") append(Text(L"CatalogResolutionErrorDependencyMissing") + L" " + pkg_id);
                    else if (error_code == L"dependency-version-unavailable") append(Text(L"CatalogResolutionErrorDependencyVersion") + L" " + pkg_id);
                    else if (error_code == L"dependency-source-ambiguous") append(Text(L"CatalogResolutionErrorAmbiguousSource") + L" " + pkg_id);
                    else if (error_code == L"package-conflict") append(Text(L"CatalogResolutionErrorConflict") + L" " + pkg_id + L" · " + conflict_id);
                    else if (error_code == L"dependency-cycle") append(Text(L"CatalogResolutionErrorCycle") + L" " + pkg_id);
                    else if (error_code == L"search-limit") append(Text(L"CatalogResolutionErrorSearchLimit"));
                    else if (error_code == L"preview-limit") append(Text(L"CatalogResolutionErrorPreviewLimit"));
                }

                if (auto const conflicts = TryGetArray(release, L"conflicts"); conflicts && conflicts->Size() > 0)
                {
                    append_string_array(release, L"conflicts", Text(L"CatalogConflictsLabel"));
                }

                if (auto const targets = TryGetArray(release, L"targets"); targets && targets->Size() > 0)
                {
                    append(Text(L"CatalogTargetsLabel") + L":");
                    for (std::uint32_t index = 0; index < targets->Size(); ++index)
                    {
                        auto const value = targets->GetAt(index);
                        if (value.ValueType() != JsonValueType::Object) continue;
                        auto const target = value.GetObject();
                        append(hstring(L"• ") + TryGetString(target, L"game_id").value_or(hstring{})
                            + L" · " + TryGetString(target, L"operating_system").value_or(hstring{})
                            + L" · " + TryGetString(target, L"architecture").value_or(hstring{}));
                        append_string_array(target, L"game_builds", Text(L"CatalogGameBuildsLabel"));
                        append_string_array(target, L"runtimes", Text(L"CatalogRuntimesLabel"));
                    }
                }

                if (auto const artifacts = TryGetArray(release, L"artifacts"); artifacts && artifacts->Size() > 0)
                {
                    append(Text(L"CatalogArtifactsLabel") + L":");
                    for (std::uint32_t index = 0; index < artifacts->Size(); ++index)
                    {
                        auto const value = artifacts->GetAt(index);
                        if (value.ValueType() != JsonValueType::Object) continue;
                        auto const artifact = value.GetObject();
                        auto const size_bytes = TryGetUnsigned(artifact, L"size_bytes").value_or(0);
                        auto const sha256 = TryGetString(artifact, L"sha256");
                        auto const checksum_status = TryGetString(artifact, L"checksum_status").value_or(hstring{});
                        auto const hash_display = sha256 && !sha256->empty()
                            ? *sha256
                            : (checksum_status == L"computed-on-download"
                                ? Text(L"CatalogChecksumComputedOnDownload")
                                : Text(L"CatalogChecksumUnavailable"));
                        append(hstring(L"• ") + TryGetString(artifact, L"filename").value_or(hstring{}));
                        append(hstring(L"  ") + Text(L"CatalogArtifactPlatformLabel") + L": "
                            + TryGetString(artifact, L"operating_system").value_or(hstring{}) + L" · "
                            + TryGetString(artifact, L"architecture").value_or(hstring{}));
                        append(hstring(L"  ") + Text(L"CatalogArtifactSizeLabel") + L": " + FormatByteSize(size_bytes));
                        append(hstring(L"  ") + Text(L"CatalogArtifactHashLabel") + L": " + hash_display);
                        append(hstring(L"  ") + Text(L"CatalogArtifactUrlLabel") + L": "
                            + TryGetString(artifact, L"download_url").value_or(hstring{}));
                    }
                }
                if (release_index + 1U < display_limit)
                {
                    append(L"");
                }
            }
        }
        return hstring(details);
    }
}
