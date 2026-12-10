#include "pch.h"
#include "NativeFileDialogs.h"

using namespace winrt;

namespace
{
    constexpr wchar_t json_file_pattern[] = L"*.json";

    hstring FileSystemPath(IFileDialog* dialog)
    {
        ::Microsoft::WRL::ComPtr<IShellItem> item;
        auto result = dialog->GetResult(&item);
        if (FAILED(result))
        {
            throw hresult_error(result, L"The selected file could not be opened.");
        }
        PWSTR raw_path{};
        result = item->GetDisplayName(SIGDN_FILESYSPATH, &raw_path);
        if (FAILED(result) || raw_path == nullptr)
        {
            throw hresult_error(FAILED(result) ? result : E_FAIL, L"The selected file path is unavailable.");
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

std::optional<hstring> ShowOpenJsonFile(hstring const& title, hstring const& file_type_label)
{
    ::Microsoft::WRL::ComPtr<IFileOpenDialog> dialog;
    auto result = CoCreateInstance(
        CLSID_FileOpenDialog, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&dialog));
    if (FAILED(result))
    {
        throw hresult_error(result, L"The file picker could not be opened.");
    }

    FILEOPENDIALOGOPTIONS options{};
    result = dialog->GetOptions(&options);
    if (SUCCEEDED(result))
    {
        result = dialog->SetOptions(options | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST);
    }
    if (SUCCEEDED(result))
    {
        result = dialog->SetTitle(title.c_str());
    }
    if (SUCCEEDED(result))
    {
        COMDLG_FILTERSPEC filter{ file_type_label.c_str(), json_file_pattern };
        result = dialog->SetFileTypes(1, &filter);
    }
    if (SUCCEEDED(result))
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
        throw hresult_error(result, L"The file picker could not complete.");
    }
    return FileSystemPath(dialog.Get());
}

std::optional<hstring> ShowSaveJsonFile(
    hstring const& title,
    hstring const& file_type_label,
    hstring const& suggested_file_name)
{
    ::Microsoft::WRL::ComPtr<IFileSaveDialog> dialog;
    auto result = CoCreateInstance(
        CLSID_FileSaveDialog, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&dialog));
    if (FAILED(result))
    {
        throw hresult_error(result, L"The save picker could not be opened.");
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
        COMDLG_FILTERSPEC filter{ file_type_label.c_str(), json_file_pattern };
        result = dialog->SetFileTypes(1, &filter);
    }
    if (SUCCEEDED(result))
    {
        result = dialog->SetFileTypeIndex(1);
    }
    if (SUCCEEDED(result))
    {
        result = dialog->SetDefaultExtension(L"json");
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
        throw hresult_error(result, L"The save picker could not complete.");
    }
    return FileSystemPath(dialog.Get());
}
