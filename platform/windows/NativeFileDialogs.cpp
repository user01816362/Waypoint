#include "pch.h"
#include <winrt/Microsoft.Windows.ApplicationModel.Resources.h>
#include "NativeFileDialogs.h"

using namespace winrt;

namespace
{
    constexpr wchar_t json_file_pattern[] = L"*.json";
    constexpr wchar_t zip_file_pattern[] = L"*.zip";

    hstring FileSystemPath(IFileDialog* dialog)
    {
        ::Microsoft::WRL::ComPtr<IShellItem> item;
        auto result = dialog->GetResult(&item);
        if (FAILED(result))
        {
            throw hresult_error(result, winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSelectedFileCouldNotBeOpened"));
        }
        PWSTR raw_path{};
        result = item->GetDisplayName(SIGDN_FILESYSPATH, &raw_path);
        if (FAILED(result) || raw_path == nullptr)
        {
            throw hresult_error(FAILED(result) ? result : E_FAIL, winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSelectedFilePathIsUnavailable"));
        }
        hstring path(raw_path);
        CoTaskMemFree(raw_path);
        return path;
    }

    bool IsCancelled(HRESULT result)
    {
        return result == HRESULT_FROM_WIN32(ERROR_CANCELLED);
    }
}

namespace
{
    std::optional<hstring> ShowOpenDialog(
        hstring const& title,
        COMDLG_FILTERSPEC const* filter,
        FILEOPENDIALOGOPTIONS required_options)
{
    ::Microsoft::WRL::ComPtr<IFileOpenDialog> dialog;
    auto result = CoCreateInstance(
        CLSID_FileOpenDialog, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&dialog));
    if (FAILED(result))
    {
        throw hresult_error(result, winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheFilePickerCouldNotBeOpened"));
    }

    FILEOPENDIALOGOPTIONS options{};
    result = dialog->GetOptions(&options);
    if (SUCCEEDED(result))
    {
        result = dialog->SetOptions(options | required_options);
    }
    if (SUCCEEDED(result))
    {
        result = dialog->SetTitle(title.c_str());
    }
    if (SUCCEEDED(result) && filter != nullptr)
    {
        result = dialog->SetFileTypes(1, filter);
    }
    if (SUCCEEDED(result) && filter != nullptr)
    {
        result = dialog->SetFileTypeIndex(1);
    }
    if (SUCCEEDED(result))
    {
        result = dialog->Show(GetActiveWindow());
    }
    if (IsCancelled(result))
    {
        return std::nullopt;
    }
    if (FAILED(result))
    {
        throw hresult_error(result, winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheFilePickerCouldNotComplete"));
    }
    return FileSystemPath(dialog.Get());
}
}

std::optional<hstring> ShowOpenJsonFile(hstring const& title, hstring const& file_type_label)
{
    COMDLG_FILTERSPEC filter{ file_type_label.c_str(), L"*.json;*.zip" };
    return ShowOpenDialog(title, &filter, FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST);
}

std::optional<hstring> ShowOpenZipFile(hstring const& title, hstring const& file_type_label)
{
    COMDLG_FILTERSPEC filter{ file_type_label.c_str(), L"*.zip;*.dll;*.dylib;*.so" };
    return ShowOpenDialog(title, &filter, FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST);
}

std::optional<hstring> ShowPickFolder(hstring const& title)
{
    return ShowOpenDialog(title, nullptr, FOS_FORCEFILESYSTEM | FOS_PICKFOLDERS | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR);
}

std::optional<hstring> ShowSaveJsonFile(
    hstring const& title,
    hstring const& file_type_label,
    hstring const& suggested_file_name, bool zip)
{
    ::Microsoft::WRL::ComPtr<IFileSaveDialog> dialog;
    auto result = CoCreateInstance(
        CLSID_FileSaveDialog, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&dialog));
    if (FAILED(result))
    {
        throw hresult_error(result, winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSavePickerCouldNotBeOpened"));
    }

    FILEOPENDIALOGOPTIONS options{};
    result = dialog->GetOptions(&options);
    if (SUCCEEDED(result))
    {
        result = dialog->SetOptions(options | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_OVERWRITEPROMPT);
    }
    if (SUCCEEDED(result))
    {
        result = dialog->SetTitle(title.c_str());
    }
    if (SUCCEEDED(result))
    {
        COMDLG_FILTERSPEC filter{ file_type_label.c_str(), zip ? zip_file_pattern : json_file_pattern };
        result = dialog->SetFileTypes(1, &filter);
    }
    if (SUCCEEDED(result))
    {
        result = dialog->SetFileTypeIndex(1);
    }
    if (SUCCEEDED(result))
    {
        result = dialog->SetDefaultExtension(zip ? L"zip" : L"json");
    }
    if (SUCCEEDED(result))
    {
        result = dialog->SetFileName(suggested_file_name.c_str());
    }
    if (SUCCEEDED(result))
    {
        result = dialog->Show(GetActiveWindow());
    }
    if (IsCancelled(result))
    {
        return std::nullopt;
    }
    if (FAILED(result))
    {
        throw hresult_error(result, winrt::Microsoft::Windows::ApplicationModel::Resources::ResourceLoader().GetString(L"ErrorTheSavePickerCouldNotComplete"));
    }
    return FileSystemPath(dialog.Get());
}
